//! Scene geometry out of WASM as flat number buffers instead of JSON text.

use crate::graphing::{GraphOutput, Point, VertexColors};
use crate::scene::Scene;
use serde::Serialize;

/// `[offset, length]` in elements of a buffer.
type Range = [usize; 2];

#[derive(Serialize, Default)]
struct RowLayout {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    segments: Vec<Range>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    contours: Vec<Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    points: Option<Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inequality_mesh: Option<Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    polygon_mesh: Option<Range>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    connected_paths: Vec<Range>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    styled_contours: Vec<Range>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    space_segments: Vec<Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    points3d: Option<Range>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    connected_paths3d: Vec<Range>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    polygons: Vec<Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vertex_colors: Option<ColorLayout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    surface: Option<SurfaceLayout>,
}

/// `normals` is absent for a mesh the engine gave no exact normals for; the
/// receiver averages face normals of the (f32) positions then.
#[derive(Serialize)]
struct SurfaceLayout {
    positions: Range,
    #[serde(skip_serializing_if = "Option::is_none")]
    normals: Option<Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colors: Option<Range>,
}

/// Ranges (in the `f64` buffer, four numbers per color) of `VertexColors`.
#[derive(Serialize, Default)]
struct ColorLayout {
    segments: Vec<Range>,
    contours: Vec<Range>,
    styled_contours: Vec<Range>,
    connected_paths: Vec<Range>,
    space_segments: Vec<Range>,
    connected_paths3d: Vec<Range>,
    points: Range,
    points3d: Range,
    polygons: Vec<Range>,
    polygon_mesh: Range,
    inequality_mesh: Range,
}

pub struct Packed {
    pub json: String,
    pub layout: String,
    pub f64s: Vec<f64>,
    pub f32s: Vec<f32>,
}

const NON_FINITE: &str = "Non-finite result cannot be represented in JSON";

struct Writer {
    f64s: Vec<f64>,
    f32s: Vec<f32>,
}

impl Writer {
    fn values(&mut self, values: impl IntoIterator<Item = f64>) -> Result<Range, String> {
        let start = self.f64s.len();
        for v in values {
            // The JSON route rejects a non-finite number anywhere in the response.
            if !v.is_finite() {
                return Err(NON_FINITE.into());
            }
            self.f64s.push(v);
        }
        Ok([start, self.f64s.len() - start])
    }
    fn points(&mut self, points: &[Point]) -> Result<Range, String> {
        self.values(points.iter().flat_map(|p| [p.x, p.y]))
    }
    fn triangles(&mut self, tris: &[[Point; 3]]) -> Result<Range, String> {
        self.values(tris.iter().flatten().flat_map(|p| [p.x, p.y]))
    }
    fn colors<'a>(&mut self, colors: impl IntoIterator<Item = &'a [f32; 4]>) -> Result<Range, String> {
        self.values(colors.into_iter().flatten().map(|&c| f64::from(c)))
    }
    fn color_paths(&mut self, paths: &[Vec<[f32; 4]>]) -> Result<Vec<Range>, String> {
        paths.iter().map(|path| self.colors(path)).collect()
    }
    fn floats(&mut self, values: impl IntoIterator<Item = f32>) -> Range {
        let start = self.f32s.len();
        self.f32s.extend(values);
        [start, self.f32s.len() - start]
    }
}

fn take_graph(graph: &mut GraphOutput, out: &mut Writer) -> Result<RowLayout, String> {
    let mut row = RowLayout::default();
    for path in std::mem::take(&mut graph.segments) {
        row.segments.push(out.points(&path)?);
    }
    for path in std::mem::take(&mut graph.contours) {
        row.contours.push(out.points(&path)?);
    }
    if !graph.points.is_empty() {
        row.points = Some(out.points(&std::mem::take(&mut graph.points))?);
    }
    if !graph.inequality_mesh.is_empty() {
        row.inequality_mesh = Some(out.triangles(&std::mem::take(&mut graph.inequality_mesh))?);
    }
    if !graph.polygon_mesh.is_empty() {
        row.polygon_mesh = Some(out.triangles(&std::mem::take(&mut graph.polygon_mesh))?);
    }
    for path in &mut graph.connected_paths {
        row.connected_paths.push(out.points(&std::mem::take(&mut path.points))?);
    }
    for contour in &mut graph.styled_contours {
        row.styled_contours.push(out.points(&std::mem::take(&mut contour.points))?);
    }
    for path in std::mem::take(&mut graph.space_segments) {
        row.space_segments.push(out.values(path.iter().flat_map(|p| [p.x, p.y, p.z]))?);
    }
    if !graph.points3d.is_empty() {
        let points = std::mem::take(&mut graph.points3d);
        row.points3d = Some(out.values(points.iter().flat_map(|p| [p.x, p.y, p.z]))?);
    }
    for path in &mut graph.connected_paths3d {
        let points = std::mem::take(&mut path.points);
        row.connected_paths3d.push(out.values(points.iter().flat_map(|p| [p.x, p.y, p.z]))?);
    }
    for polygon in &mut graph.polygons {
        let vertices = std::mem::take(&mut polygon.vertices);
        row.polygons.push(out.values(vertices.iter().flat_map(|v| [v.x, v.y]))?);
    }
    if let Some(colors) = graph.vertex_colors.take() {
        let VertexColors {
            segments,
            contours,
            styled_contours,
            connected_paths,
            points,
            space_segments,
            connected_paths3d,
            points3d,
            polygons,
            polygon_mesh,
            inequality_mesh,
        } = colors;
        row.vertex_colors = Some(ColorLayout {
            segments: out.color_paths(&segments)?,
            contours: out.color_paths(&contours)?,
            styled_contours: out.color_paths(&styled_contours)?,
            connected_paths: out.color_paths(&connected_paths)?,
            space_segments: out.color_paths(&space_segments)?,
            connected_paths3d: out.color_paths(&connected_paths3d)?,
            points: out.colors(&points)?,
            points3d: out.colors(&points3d)?,
            polygons: out.color_paths(&polygons)?,
            polygon_mesh: out.colors(&polygon_mesh)?,
            inequality_mesh: out.colors(&inequality_mesh)?,
        });
    }
    // A mesh is laid out for the GPU here, as `surfaceMesh` would.
    let tris = &graph.surface_triangles;
    let exact = tris.iter().filter(|t| t.normals.is_some()).count();
    if !tris.is_empty() && (exact == 0 || exact == tris.len()) {
        let finite = tris.iter().all(|t| {
            t.vertices.iter().all(|v| v.is_finite())
                && t.normals.iter().flatten().all(|n| n.is_finite())
                && t.colors
                    .iter()
                    .flatten()
                    .all(|c| c.r.is_finite() && c.g.is_finite() && c.b.is_finite() && c.a.is_finite())
        });
        if !finite {
            return Err(NON_FINITE.into());
        }
        let tris = std::mem::take(&mut graph.surface_triangles);
        let positions = out.floats(
            tris.iter()
                .flat_map(|t| t.vertices.iter().flat_map(|v| [v.x as f32, v.y as f32, v.z as f32])),
        );
        let normals = (exact > 0).then(|| {
            out.floats(tris.iter().flat_map(|t| {
                t.normals
                    .iter()
                    .flatten()
                    .flat_map(|n| [n.x as f32, n.y as f32, n.z as f32])
            }))
        });
        let colors = tris.iter().any(|t| t.colors.is_some()).then(|| {
            out.floats(tris.iter().flat_map(|t| {
                (0..3).flat_map(move |j| match &t.colors {
                    Some(c) => [c[j].r as f32, c[j].g as f32, c[j].b as f32, c[j].a as f32],
                    None => [-1.0; 4],
                })
            }))
        });
        row.surface = Some(SurfaceLayout {
            positions,
            normals,
            colors,
        });
    }
    Ok(row)
}

pub fn pack(scene: Scene) -> Result<Packed, String> {
    pack_rows(scene, false)
}

/// [`pack`] for hosts: a row holding a non-finite number gets the error itself, and the others are sent.
pub fn pack_contained(scene: Scene) -> Result<Packed, String> {
    pack_rows(scene, true)
}

fn pack_rows(mut scene: Scene, contain: bool) -> Result<Packed, String> {
    let mut out = Writer {
        f64s: Vec::new(),
        f32s: Vec::new(),
    };
    let mut rows = Vec::with_capacity(scene.rows.len());
    for row in &mut scene.rows {
        let (f64s, f32s) = (out.f64s.len(), out.f32s.len());
        rows.push(match row.graph.as_mut().map(|graph| take_graph(graph, &mut out)) {
            Some(Ok(layout)) => Some(layout),
            Some(Err(error)) if contain => {
                out.f64s.truncate(f64s);
                out.f32s.truncate(f32s);
                row.graph = None;
                row.result.error = Some(error);
                None
            }
            Some(Err(error)) => return Err(error),
            None => None,
        });
    }
    // What stayed out of the buffers is checked here, at no cost unless something is wrong.
    let json = super::response_json(&scene).or_else(|error| {
        if !contain {
            return Err(error);
        }
        for (row, layout) in scene.rows.iter_mut().zip(&mut rows) {
            if row.contain_non_finite() {
                *layout = None;
            }
        }
        super::response_json(&scene)
    })?;
    let layout = serde_json::to_string(&rows).map_err(|e| e.to_string())?;
    Ok(Packed {
        json,
        layout,
        f64s: out.f64s,
        f32s: out.f32s,
    })
}

/// Frame for one binary message: four little-endian `u32` (JSON bytes, layout bytes, `f64` count, `f32`
/// count), the JSON, the layout, zero padding to a multiple of 8, the `f64`s, then the `f32`s.
const HEADER: usize = 16;

fn padding(len: usize) -> usize {
    (8 - len % 8) % 8
}

impl Packed {
    pub fn into_frame(self) -> Vec<u8> {
        let (json, layout) = (self.json.as_bytes(), self.layout.as_bytes());
        let text = HEADER + json.len() + layout.len();
        let mut out = Vec::with_capacity(text + 7 + self.f64s.len() * 8 + self.f32s.len() * 4);
        for n in [json.len(), layout.len(), self.f64s.len(), self.f32s.len()] {
            out.extend_from_slice(&(n as u32).to_le_bytes());
        }
        out.extend_from_slice(json);
        out.extend_from_slice(layout);
        out.resize(text + padding(text), 0);
        for v in &self.f64s {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in &self.f32s {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }
}

/// A response with no packed geometry, in the same frame.
pub fn frame_json(json: &[u8]) -> Vec<u8> {
    Packed {
        json: String::from_utf8_lossy(json).into_owned(),
        layout: String::new(),
        f64s: Vec::new(),
        f32s: Vec::new(),
    }
    .into_frame()
}

/// Splits a frame back into its parts (used by tests; the desktop UI does this in JS).
pub fn decode_frame(frame: &[u8]) -> Result<Packed, String> {
    let bad = || "Malformed engine frame".to_string();
    let word = |i: usize| -> Result<usize, String> {
        let b = frame.get(i * 4..i * 4 + 4).ok_or_else(bad)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let (jl, ll, nf64, nf32) = (word(0)?, word(1)?, word(2)?, word(3)?);
    let text = HEADER + jl + ll;
    let start = text + padding(text);
    let at = |from: usize, len: usize| frame.get(from..from + len).ok_or_else(bad);
    let json = String::from_utf8(at(HEADER, jl)?.to_vec()).map_err(|_| bad())?;
    let layout = String::from_utf8(at(HEADER + jl, ll)?.to_vec()).map_err(|_| bad())?;
    let f64s = at(start, nf64 * 8)?
        .as_chunks::<8>()
        .0
        .iter()
        .map(|&bytes| f64::from_le_bytes(bytes))
        .collect();
    let f32s = at(start + nf64 * 8, nf32 * 4)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect();
    Ok(Packed { json, layout, f64s, f32s })
}
