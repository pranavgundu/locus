use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default)]
struct C {
    re: f64,
    im: f64,
}
impl C {
    fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
    fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }
    fn add(self, b: Self) -> Self {
        Self::new(self.re + b.re, self.im + b.im)
    }
    fn sub(self, b: Self) -> Self {
        Self::new(self.re - b.re, self.im - b.im)
    }
    fn mul(self, b: Self) -> Self {
        Self::new(
            self.re * b.re - self.im * b.im,
            self.re * b.im + self.im * b.re,
        )
    }
    fn div(self, b: Self) -> Self {
        let d = b.re * b.re + b.im * b.im;
        Self::new(
            (self.re * b.re + self.im * b.im) / d,
            (self.im * b.re - self.re * b.im) / d,
        )
    }
    fn scale(self, k: f64) -> Self {
        Self::new(self.re * k, self.im * k)
    }
}

fn complex_eigenvalues(data: &[Vec<f64>]) -> Result<Vec<C>, String> {
    let n = data.len();
    let scale = data.iter().flatten().fold(0.0_f64, |m, x| m.max(x.abs()));
    if scale == 0.0 {
        return Ok(vec![C::default(); n]);
    }
    let flat: Vec<f64> = data.iter().flatten().map(|x| x / scale).collect();
    let matrix = nalgebra::DMatrix::from_row_slice(n, n, &flat);
    // Bound Schur iterations independently of matrix size so pathological
    // inputs fail predictably instead of consuming an unbounded worker turn.
    let max_iterations = (50_000_000usize / n.saturating_mul(n).max(1)).clamp(64, 2048);
    let schur = nalgebra::linalg::Schur::try_new(matrix, 32.0 * f64::EPSILON, max_iterations)
        .ok_or_else(|| {
            "General eigensolver did not converge within its iteration budget".to_string()
        })?;
    let mut values: Vec<C> = schur
        .complex_eigenvalues()
        .iter()
        .map(|z| C::new(z.re * scale, z.im * scale))
        .collect();
    values.sort_by(|x, y| x.re.total_cmp(&y.re).then(x.im.total_cmp(&y.im)));
    if values
        .iter()
        .any(|z| !z.re.is_finite() || !z.im.is_finite())
    {
        return Err("Eigenvalue overflow".into());
    }
    Ok(values)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Vec<f64>>", into = "Vec<Vec<f64>>")]
pub struct Matrix {
    data: Vec<Vec<f64>>,
}
impl TryFrom<Vec<Vec<f64>>> for Matrix {
    type Error = String;
    fn try_from(data: Vec<Vec<f64>>) -> Result<Self, String> {
        Self::new(data)
    }
}
impl From<Matrix> for Vec<Vec<f64>> {
    fn from(m: Matrix) -> Self {
        m.data
    }
}
impl Matrix {
    pub fn new(data: Vec<Vec<f64>>) -> Result<Self, String> {
        if data.is_empty() || data[0].is_empty() || data.len() > 256 || data[0].len() > 256 {
            return Err("Matrix dimensions must be between 1 and 256".into());
        }
        let cols = data[0].len();
        if data
            .iter()
            .any(|r| r.len() != cols || r.iter().any(|v| !v.is_finite()))
        {
            return Err("Matrix must be rectangular and finite".into());
        }
        Ok(Self { data })
    }
    pub fn rows(&self) -> usize {
        self.data.len()
    }
    pub fn cols(&self) -> usize {
        self.data[0].len()
    }
    pub fn data(&self) -> &[Vec<f64>] {
        &self.data
    }
    pub fn identity(n: usize) -> Result<Self, String> {
        if n == 0 || n > 256 {
            return Err("Invalid matrix dimension".into());
        }
        let mut data = vec![vec![0.; n]; n];
        for (i, row) in data.iter_mut().enumerate() {
            row[i] = 1.;
        }
        Self::new(data)
    }
    pub fn transpose(&self) -> Self {
        Self {
            data: (0..self.cols())
                .map(|j| (0..self.rows()).map(|i| self.data[i][j]).collect())
                .collect(),
        }
    }
    pub fn add(&self, other: &Self) -> Result<Self, String> {
        if (self.rows(), self.cols()) != (other.rows(), other.cols()) {
            return Err("Matrix dimensions must match".into());
        }
        Self::new(
            self.data
                .iter()
                .zip(&other.data)
                .map(|(a, b)| a.iter().zip(b).map(|(x, y)| x + y).collect())
                .collect(),
        )
    }
    pub fn scale(&self, factor: f64) -> Result<Self, String> {
        Self::new(
            self.data
                .iter()
                .map(|r| r.iter().map(|v| v * factor).collect())
                .collect(),
        )
    }
    pub fn multiply(&self, other: &Self) -> Result<Self, String> {
        if self.cols() != other.rows() {
            return Err("Inner matrix dimensions must match".into());
        }
        // Transpose once so each dot product reads contiguous memory on both
        // sides. Keep the reduction order unchanged for reproducible f64 results.
        let columns: Vec<Vec<f64>> = (0..other.cols())
            .map(|j| other.data.iter().map(|row| row[j]).collect())
            .collect();
        let multiply_row = |row: &Vec<f64>| -> Vec<f64> {
            columns
                .iter()
                .map(|column| row.iter().zip(column).map(|(a, b)| a * b).sum())
                .collect()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let rows = {
            use rayon::prelude::*;
            if self
                .rows()
                .saturating_mul(self.cols())
                .saturating_mul(other.cols())
                >= 262_144
            {
                self.data.par_iter().map(multiply_row).collect()
            } else {
                self.data.iter().map(multiply_row).collect()
            }
        };
        #[cfg(target_arch = "wasm32")]
        let rows = self.data.iter().map(multiply_row).collect();
        Self::new(rows)
    }

    pub fn subtract(&self, other: &Self) -> Result<Self, String> {
        self.add(&other.scale(-1.)?)
    }
    pub fn trace(&self) -> Result<f64, String> {
        self.square()?;
        let diagonal = || (0..self.rows()).map(|i| self.data[i][i]);
        let value = diagonal().sum::<f64>();
        let value = if value.is_finite() {
            value
        } else {
            let scale = diagonal().map(f64::abs).fold(0.0, f64::max);
            diagonal().map(|v| v / scale).sum::<f64>() * scale
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err("Trace overflow".into())
        }
    }

    pub fn select(&self, rows: Option<&[usize]>, cols: Option<&[usize]>) -> Result<Self, String> {
        let all_rows: Vec<_> = (1..=self.rows()).collect();
        let all_cols: Vec<_> = (1..=self.cols()).collect();
        let rows = rows.unwrap_or(&all_rows);
        let cols = cols.unwrap_or(&all_cols);
        if rows.is_empty()
            || cols.is_empty()
            || rows.iter().any(|&r| r == 0 || r > self.rows())
            || cols.iter().any(|&c| c == 0 || c > self.cols())
        {
            return Err("Matrix index out of bounds".into());
        }
        Self::new(
            rows.iter()
                .map(|&r| cols.iter().map(|&c| self.data[r - 1][c - 1]).collect())
                .collect(),
        )
    }
    pub fn transform_point(&self, point: &[f64]) -> Result<Vec<f64>, String> {
        if self.cols() != point.len() || !matches!(point.len(), 2 | 3) {
            return Err("Point transformation requires a compatible 2D or 3D matrix".into());
        }
        let column = Self::new(point.iter().map(|&v| vec![v]).collect())?;
        Ok(self
            .multiply(&column)?
            .data
            .into_iter()
            .map(|r| r[0])
            .collect())
    }
    pub fn block(blocks: Vec<Vec<Self>>) -> Result<Self, String> {
        if blocks.is_empty() || blocks[0].is_empty() {
            return Err("Block matrix cannot be empty".into());
        }
        let ncols = blocks[0].len();
        let widths: Vec<_> = blocks[0].iter().map(Self::cols).collect();
        if widths.iter().sum::<usize>() > 256 {
            return Err("Block matrix exceeds column limit".into());
        }
        let mut data = Vec::new();
        for row in blocks {
            if row.len() != ncols
                || row
                    .iter()
                    .enumerate()
                    .any(|(i, b)| b.cols() != widths[i] || b.rows() != row[0].rows())
            {
                return Err("Incompatible block dimensions".into());
            }
            for i in 0..row[0].rows() {
                data.push(row.iter().flat_map(|b| b.data[i].iter().copied()).collect());
                if data.len() > 256 {
                    return Err("Block matrix exceeds dimension limit".into());
                }
            }
        }
        Self::new(data)
    }
    fn reduction(&self, tolerance: f64) -> Result<(Self, usize), String> {
        if !tolerance.is_finite() || tolerance < 0. {
            return Err("RREF tolerance must be finite and nonnegative".into());
        }
        let scale = self
            .data
            .iter()
            .flatten()
            .fold(0_f64, |a, b| a.max(b.abs()));
        let threshold = tolerance * scale;
        if !threshold.is_finite() {
            return Err("RREF tolerance overflow".into());
        }
        let mut data = self.data.clone();
        let mut rank = 0;
        for col in 0..self.cols() {
            if rank == self.rows() {
                break;
            }
            let pivot = (rank..self.rows())
                .max_by(|&a, &b| data[a][col].abs().total_cmp(&data[b][col].abs()))
                .unwrap();
            if data[pivot][col].abs() <= threshold {
                for row in data.iter_mut().skip(rank) {
                    row[col] = 0.;
                }
                continue;
            }
            data.swap(rank, pivot);
            let p = data[rank][col];
            for value in &mut data[rank] {
                *value /= p;
            }
            data[rank][col] = 1.;
            let (above, rest) = data.split_at_mut(rank);
            let (pivot_row, below) = rest.split_first_mut().unwrap();
            for row in above.iter_mut().chain(below.iter_mut()) {
                let f = row[col];
                for (value, pivot) in row.iter_mut().zip(pivot_row.iter()) {
                    *value -= f * pivot;
                }
                row[col] = 0.;
            }
            rank += 1;
        }
        Ok((Self::new(data)?, rank))
    }
    pub fn rref(&self, tolerance: f64) -> Result<Self, String> {
        Ok(self.reduction(tolerance)?.0)
    }
    pub fn ref_form(&self, tolerance: f64) -> Result<Self, String> {
        if !tolerance.is_finite() || tolerance < 0. {
            return Err("REF tolerance must be finite and nonnegative".into());
        }
        let scale = self
            .data
            .iter()
            .flatten()
            .fold(0_f64, |a, b| a.max(b.abs()));
        let threshold = tolerance * scale;
        if !threshold.is_finite() {
            return Err("REF tolerance overflow".into());
        }
        let mut data = self.data.clone();
        let mut pivot_row = 0usize;
        for col in 0..self.cols() {
            if pivot_row == self.rows() {
                break;
            }
            let pivot = (pivot_row..self.rows())
                .max_by(|&a, &b| data[a][col].abs().total_cmp(&data[b][col].abs()))
                .unwrap();
            if data[pivot][col].abs() <= threshold {
                for row in data.iter_mut().skip(pivot_row) {
                    row[col] = 0.0;
                }
                continue;
            }
            data.swap(pivot_row, pivot);
            let p = data[pivot_row][col];
            let (head, tail) = data.split_at_mut(pivot_row + 1);
            let pivot_values = &head[pivot_row];
            for row in tail.iter_mut() {
                let factor = row[col] / p;
                row[col] = 0.0;
                for j in col + 1..self.cols() {
                    row[j] -= factor * pivot_values[j];
                }
            }
            pivot_row += 1;
        }
        Self::new(data)
    }
    pub fn rank(&self, tolerance: f64) -> Result<usize, String> {
        Ok(self.reduction(tolerance)?.1)
    }
    pub fn determinant(&self) -> Result<f64, String> {
        self.square()?;
        let (mut a, row_exp, col_exp) = self.equilibrated();
        let tol = self.rows() as f64 * f64::EPSILON;
        let mut mantissa = 1.0;
        // Undo the exact power-of-two scaling: det(A) = det(R A C) * 2^(sum r + sum c).
        let mut exponent = row_exp.iter().chain(&col_exp).sum::<i32>();
        for k in 0..self.rows() {
            let p = (k..self.rows())
                .max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()))
                .unwrap();
            if a[p][k].abs() <= tol {
                return Ok(0.);
            }
            if p != k {
                a.swap(p, k);
                mantissa = -mantissa;
            }
            let pivot = a[k][k];
            if !pivot.is_finite() {
                return Err("Matrix factorization overflow".into());
            }
            // Accumulate powers of two separately. A representable result
            // must not overflow/underflow just because large pivots occur first.
            let mut normalized = pivot;
            let mut shift = 0;
            if normalized.abs() < f64::MIN_POSITIVE {
                normalized *= 4_503_599_627_370_496.0;
                shift -= 52;
            }
            let bits = normalized.to_bits();
            shift += ((bits >> 52) & 0x7ff) as i32 - 1023;
            normalized = f64::from_bits((bits & 0x800f_ffff_ffff_ffff) | (1023_u64 << 52));
            mantissa *= normalized;
            exponent += shift;
            if mantissa.abs() >= 2.0 {
                mantissa *= 0.5;
                exponent += 1;
            }
            let (head, tail) = a.split_at_mut(k + 1);
            let pivot_row = &head[k];
            for row in tail.iter_mut() {
                let factor = row[k] / pivot;
                for (value, pivot) in row.iter_mut().zip(pivot_row).skip(k + 1) {
                    *value -= factor * pivot;
                }
            }
        }
        let main_exponent = exponent.clamp(-1022, 1023);
        let det = (mantissa * 2.0_f64.powi(exponent - main_exponent)) * 2.0_f64.powi(main_exponent);
        if det.is_finite() {
            Ok(det)
        } else {
            Err("Determinant overflow".into())
        }
    }
    /// Scale rows then columns by exact powers of two so every row and column
    /// has largest magnitude in `[1, 2)`. Returns `R A C` with the row and
    /// column exponents `r`, `c` (entry `a_ij` is multiplied by `2^-(r_i+c_j)`).
    /// A pivot at or below `n * EPSILON` is then a genuine numerical zero,
    /// whatever the original row or column scaling.
    fn equilibrated(&self) -> (Vec<Vec<f64>>, Vec<i32>, Vec<i32>) {
        fn exp_of(m: f64) -> i32 {
            if m <= 0.0 || !m.is_finite() {
                0
            } else if m < f64::MIN_POSITIVE {
                ((m * 4_503_599_627_370_496.0).to_bits() >> 52 & 0x7ff) as i32 - 1023 - 52
            } else {
                (m.to_bits() >> 52 & 0x7ff) as i32 - 1023
            }
        }
        let (n, m) = (self.rows(), self.cols());
        let mut a = self.data.clone();
        let finite_max = |m: f64, x: f64| if x.is_finite() { m.max(x.abs()) } else { m };
        let row_exp: Vec<i32> = a
            .iter()
            .map(|row| exp_of(row.iter().fold(0.0, |m, &x| finite_max(m, x))))
            .collect();
        for (row, &e) in a.iter_mut().zip(&row_exp) {
            for x in row.iter_mut() {
                *x = ldexp(*x, -e);
            }
        }
        let col_exp: Vec<i32> = (0..m)
            .map(|j| exp_of((0..n).fold(0.0, |m, i| finite_max(m, a[i][j]))))
            .collect();
        for row in a.iter_mut() {
            for (x, &e) in row.iter_mut().zip(&col_exp) {
                *x = ldexp(*x, -e);
            }
        }
        (a, row_exp, col_exp)
    }
    fn square(&self) -> Result<(), String> {
        if self.rows() == self.cols() {
            Ok(())
        } else {
            Err("Square matrix required".into())
        }
    }
    pub fn inverse(&self) -> Result<Self, String> {
        self.solve(&Self::identity(self.rows())?)
    }
    /// Return the classical adjugate. Use the inverse identity for regular
    /// matrices and cofactors when a singular matrix still has a useful result.
    pub fn adjugate(&self) -> Result<Self, String> {
        self.square()?;
        let n = self.rows();
        if n == 1 {
            return Self::new(vec![vec![1.]]);
        }
        let scale = self
            .data
            .iter()
            .flatten()
            .fold(0.0_f64, |largest, value| largest.max(value.abs()));
        if scale > 0.0 {
            let normalized = Self::new(
                self.data
                    .iter()
                    .map(|row| row.iter().map(|value| value / scale).collect())
                    .collect(),
            )?;
            if let (Ok(inverse), Ok(det)) = (normalized.inverse(), normalized.determinant()) {
                let factor = scale.powf((n - 1) as f64);
                if !factor.is_finite() {
                    return Err("Adjugate overflow".into());
                }
                return inverse.scale(det)?.scale(factor);
            }
        }
        if n.saturating_pow(5) > 50_000_000 {
            return Err("Adjugate of a large singular matrix exceeds its work budget".into());
        }
        let mut result = vec![vec![0.; n]; n];
        for (col, column) in result.iter_mut().enumerate() {
            for (row, slot) in column.iter_mut().enumerate() {
                let minor = self
                    .data
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != row)
                    .map(|(_, values)| {
                        values
                            .iter()
                            .enumerate()
                            .filter(|(j, _)| *j != col)
                            .map(|(_, v)| *v)
                            .collect()
                    })
                    .collect();
                let determinant = Self::new(minor)?.determinant()?;
                *slot = if (row + col) % 2 == 0 {
                    determinant
                } else {
                    -determinant
                };
            }
        }
        Self::new(result)
    }

    /// Jacobi eigensolver for real symmetric matrices. Eigenvectors are
    /// returned as columns in the same order as ascending eigenvalues.
    pub fn symmetric_eigen(&self) -> Result<(Vec<f64>, Self), String> {
        self.square()?;
        let n = self.rows();
        let scale = self
            .data
            .iter()
            .flatten()
            .fold(0.0_f64, |m, x| m.max(x.abs()));
        let symmetry_tolerance = 1e-12 * scale.max(f64::MIN_POSITIVE);
        for i in 0..n {
            for j in 0..i {
                if (self.data[i][j] - self.data[j][i]).abs() > symmetry_tolerance {
                    return Err(
                        "eigenvalues and eigenvectors currently require a real symmetric matrix"
                            .into(),
                    );
                }
            }
        }
        let mut a = self.data.clone();
        let mut vectors = Self::identity(n)?.data;
        const MAX_SWEEPS: usize = 64;
        if n.saturating_mul(n)
            .saturating_mul(n)
            .saturating_mul(MAX_SWEEPS)
            > 50_000_000
        {
            return Err("Symmetric eigensolver exceeds its work budget".into());
        }
        let tolerance = f64::EPSILON * scale.max(f64::MIN_POSITIVE) * (n as f64).max(1.0);
        for _ in 0..MAX_SWEEPS {
            let mut largest = 0.0_f64;
            for p in 0..n {
                for q in p + 1..n {
                    let apq = a[p][q].abs();
                    largest = largest.max(apq);
                    if apq <= tolerance {
                        continue;
                    }
                    let tau = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                    let sign = if tau == 0.0 { 1.0 } else { tau.signum() };
                    let t = sign / (tau.abs() + tau.abs().hypot(1.0));
                    let c = 1.0 / (1.0 + t * t).sqrt();
                    let s = t * c;
                    let app = a[p][p];
                    let aqq = a[q][q];
                    a[p][p] = app - t * a[p][q];
                    a[q][q] = aqq + t * a[p][q];
                    a[p][q] = 0.0;
                    a[q][p] = 0.0;
                    for k in 0..n {
                        if k != p && k != q {
                            let akp = a[k][p];
                            let akq = a[k][q];
                            a[k][p] = c * akp - s * akq;
                            a[p][k] = a[k][p];
                            a[k][q] = s * akp + c * akq;
                            a[q][k] = a[k][q];
                        }
                        let vkp = vectors[k][p];
                        let vkq = vectors[k][q];
                        vectors[k][p] = c * vkp - s * vkq;
                        vectors[k][q] = s * vkp + c * vkq;
                    }
                }
            }
            if largest <= tolerance {
                break;
            }
        }
        let mut off_diagonal = 0.0_f64;
        for (i, row) in a.iter().enumerate() {
            for value in row.iter().skip(i + 1) {
                off_diagonal = off_diagonal.max(value.abs());
            }
        }
        if off_diagonal > tolerance * 8. {
            return Err("symmetric eigensolver did not converge".into());
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&i, &j| a[i][i].total_cmp(&a[j][j]));
        let values = order.iter().map(|&i| a[i][i]).collect();
        let sorted_vectors = (0..n)
            .map(|row| order.iter().map(|&col| vectors[row][col]).collect())
            .collect();
        Ok((values, Self::new(sorted_vectors)?))
    }
    /// Eigenvalues for symmetric matrices, all real 2x2 matrices, and larger
    /// triangular matrices. Complex conjugate pairs are returned as (re, im).
    pub fn eigenvalues_general(&self) -> Result<Vec<(f64, f64)>, String> {
        self.square()?;
        let n = self.rows();
        let scale = self
            .data
            .iter()
            .flatten()
            .fold(0.0_f64, |m, x| m.max(x.abs()))
            .max(f64::MIN_POSITIVE);
        let symmetric = (0..n).all(|i| (0..i).all(|j| self.data[i][j] == self.data[j][i]));
        if symmetric && let Ok((values, _)) = self.symmetric_eigen() {
            return Ok(values.into_iter().map(|x| (x, 0.0)).collect());
        }
        if n == 2 {
            let (a, b, c, d) = (
                self.data[0][0] / scale,
                self.data[0][1] / scale,
                self.data[1][0] / scale,
                self.data[1][1] / scale,
            );
            let trace = a + d;
            let delta = (a - d).abs();
            let coupling = 2.0 * b.abs().sqrt() * c.abs().sqrt();
            let (root, imaginary) = if b.is_sign_negative() != c.is_sign_negative() {
                let root = if delta == 0.0 {
                    coupling
                } else {
                    (delta - coupling).abs().sqrt() * (delta + coupling).sqrt()
                };
                (root, coupling > delta)
            } else {
                (delta.hypot(coupling), false)
            };
            let mut result = if imaginary {
                let im = root * 0.5 * scale;
                let re = trace * 0.5 * scale;
                vec![(re, -im), (re, im)]
            } else {
                vec![
                    ((trace - root) * 0.5 * scale, 0.0),
                    ((trace + root) * 0.5 * scale, 0.0),
                ]
            };
            if result
                .iter()
                .any(|(re, im)| !re.is_finite() || !im.is_finite())
            {
                return Err("Eigenvalue overflow".into());
            }
            result.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
            return Ok(result);
        }
        let upper = (0..n).all(|i| (0..i).all(|j| self.data[i][j] == 0.0));
        let lower = (0..n).all(|i| (i + 1..n).all(|j| self.data[i][j] == 0.0));
        if upper || lower {
            let mut result: Vec<_> = (0..n).map(|i| (self.data[i][i], 0.0)).collect();
            result.sort_by(|x, y| x.0.total_cmp(&y.0));
            return Ok(result);
        }
        Ok(complex_eigenvalues(&self.data)?
            .into_iter()
            .map(|z| (z.re, z.im))
            .collect())
    }

    /// Complex right eigenvectors, returned as columns in the same deterministic
    /// ordering as `eigenvalues_general`. Repeated/defective roots may share a vector.
    pub fn eigenvectors_general(&self) -> Result<Vec<Vec<(f64, f64)>>, String> {
        self.square()?;
        let n = self.rows();
        if n.saturating_mul(n)
            .saturating_mul(n)
            .saturating_mul(n)
            .saturating_mul(12)
            > 50_000_000
        {
            return Err(
                "General eigenvectors exceed their work budget (maximum dimension 45)".into(),
            );
        }
        let eigenvalues: Vec<C> = self
            .eigenvalues_general()?
            .into_iter()
            .map(|(re, im)| C::new(re, im))
            .collect();
        let scale = self
            .data
            .iter()
            .flatten()
            .fold(0.0_f64, |m, x| m.max(x.abs()))
            .max(f64::MIN_POSITIVE);
        let a: Vec<Vec<C>> = self
            .data
            .iter()
            .map(|row| row.iter().map(|x| C::new(x / scale, 0.0)).collect())
            .collect();
        let mut output = Vec::with_capacity(n);
        for (column, lambda) in eigenvalues.iter().enumerate() {
            let lambda = lambda.scale(1.0 / scale);
            let perturb = C::new(1e-10 * (column + 1) as f64, 1e-10 * (column + 1) as f64);
            let mut m = a.clone();
            for (i, row) in m.iter_mut().enumerate() {
                row[i] = row[i].sub(lambda).add(perturb);
            }
            let mut v: Vec<C> = (0..n)
                .map(|i| {
                    C::new(
                        ((i + 1) * (column + 3)) as f64,
                        ((i + 2) * (column + 1)) as f64 * 0.37,
                    )
                })
                .collect();
            for _ in 0..12 {
                let mut aug: Vec<Vec<C>> = (0..n)
                    .map(|i| {
                        let mut row = m[i].clone();
                        row.push(v[i]);
                        row
                    })
                    .collect();
                for k in 0..n {
                    let p = (k..n)
                        .max_by(|&i, &j| aug[i][k].abs().total_cmp(&aug[j][k].abs()))
                        .unwrap();
                    if aug[p][k].abs() < 1e-30 {
                        continue;
                    }
                    aug.swap(k, p);
                    let pivot = aug[k][k];
                    for value in &mut aug[k][k..=n] {
                        *value = value.div(pivot);
                    }
                    let pivot_row = aug[k].clone();
                    for (i, row) in aug.iter_mut().enumerate() {
                        if i != k {
                            let f = row[k];
                            for (value, pivot_value) in row[k..=n].iter_mut().zip(&pivot_row[k..=n])
                            {
                                *value = value.sub(f.mul(*pivot_value));
                            }
                        }
                    }
                }
                v = (0..n).map(|i| aug[i][n]).collect();
                let norm = v.iter().fold(0.0_f64, |s, z| s.hypot(z.abs()));
                if !norm.is_finite() || norm == 0.0 {
                    return Err("Could not compute a general eigenvector".into());
                }
                for z in &mut v {
                    *z = z.scale(1.0 / norm);
                }
            }
            // Fix the global phase so the largest component is real and nonnegative.
            let pivot = v
                .iter()
                .max_by(|x, y| x.abs().total_cmp(&y.abs()))
                .copied()
                .unwrap_or_default();
            let phase = pivot.conj().div(C::new(pivot.abs(), 0.0));
            let v: Vec<C> = v.into_iter().map(|z| z.mul(phase)).collect();
            let residual = (0..n).fold(0.0_f64, |norm, row| {
                let av = (0..n).fold(C::default(), |s, col| s.add(a[row][col].mul(v[col])));
                norm.hypot(av.sub(lambda.mul(v[row])).abs())
            });
            if !residual.is_finite() || residual > 1e-6 * (n as f64).sqrt() {
                return Err(
                    "General eigenvector iteration did not converge to a small residual".into(),
                );
            }
            output.push(v.into_iter().map(|z| (z.re, z.im)).collect());
        }
        Ok(output)
    }

    pub fn real_eigenvectors(&self) -> Result<Self, String> {
        self.square()?;
        let n = self.rows();
        if self.data.iter().flatten().all(|x| x.is_finite())
            && let Ok((_, vectors)) = self.symmetric_eigen()
        {
            return Ok(vectors);
        }
        let eig = self.eigenvectors_general()?;
        if eig.iter().any(|v| v.iter().any(|z| z.1.abs() > 1e-9)) {
            return Err("Matrix has complex eigenvectors; use eigenvectors_general".into());
        }
        Self::new(
            (0..n)
                .map(|r| (0..n).map(|c| eig[c][r].0).collect())
                .collect(),
        )
    }

    pub fn solve(&self, rhs: &Self) -> Result<Self, String> {
        self.square()?;
        let n = self.rows();
        if rhs.rows() != n {
            return Err("Right-hand side row count must match the matrix".into());
        }
        let (mut lu, row_exp, col_exp) = self.equilibrated();
        let tol = n as f64 * f64::EPSILON;
        // Solve (R A C) y = R b, then x = C y.
        let mut result = rhs.data.clone();
        for (row, &e) in result.iter_mut().zip(&row_exp) {
            for x in row.iter_mut() {
                *x = ldexp(*x, -e);
            }
        }
        // Factor once and apply elimination to every right-hand side. Solving
        // directly avoids both forming an inverse and an extra matrix product.
        for k in 0..n {
            let pivot = (k..n)
                .max_by(|&i, &j| lu[i][k].abs().total_cmp(&lu[j][k].abs()))
                .unwrap();
            if lu[pivot][k].abs() <= tol {
                return Err("Matrix is singular".into());
            }
            lu.swap(k, pivot);
            result.swap(k, pivot);
            let (lu_top, lu_rest) = lu.split_at_mut(k + 1);
            let (res_top, res_rest) = result.split_at_mut(k + 1);
            let (lu_k, res_k) = (&lu_top[k], &res_top[k]);
            for (lu_i, res_i) in lu_rest.iter_mut().zip(res_rest.iter_mut()) {
                let factor = lu_i[k] / lu_k[k];
                lu_i[k] = 0.0;
                for (a, b) in lu_i[k + 1..n].iter_mut().zip(&lu_k[k + 1..n]) {
                    *a -= factor * b;
                }
                for (a, b) in res_i.iter_mut().zip(res_k) {
                    *a -= factor * b;
                }
            }
        }
        for i in (0..n).rev() {
            let (res_top, res_rest) = result.split_at_mut(i + 1);
            let res_i = &mut res_top[i];
            for (j, r) in res_i.iter_mut().enumerate() {
                for (k, lu_ik) in lu[i].iter().enumerate().skip(i + 1) {
                    *r -= lu_ik * res_rest[k - i - 1][j];
                }
                *r /= lu[i][i];
            }
        }
        for (row, &e) in result.iter_mut().zip(&col_exp) {
            for x in row.iter_mut() {
                *x = ldexp(*x, -e);
            }
        }
        Self::new(result)
    }
    pub fn power(&self, exponent: i32) -> Result<Self, String> {
        self.square()?;
        let magnitude = exponent.unsigned_abs();
        let products = magnitude.count_ones() as usize
            + (32 - magnitude.leading_zeros()).saturating_sub(1) as usize;
        if self.rows().saturating_pow(3).saturating_mul(products) > 50_000_000 {
            return Err("Matrix power exceeds its work budget".into());
        }
        let mut base = if exponent < 0 {
            self.inverse()?
        } else {
            self.clone()
        };
        let mut result = Self::identity(self.rows())?;
        let mut n = exponent.unsigned_abs();
        while n > 0 {
            if n & 1 == 1 {
                result = result.multiply(&base)?;
            }
            n >>= 1;
            if n > 0 {
                base = base.multiply(&base)?;
            }
        }
        Ok(result)
    }
}
/// `x * 2^e` computed in two halves so `e` may exceed the exponent range of one factor.
fn ldexp(x: f64, e: i32) -> f64 {
    let h = e / 2;
    x * 2.0_f64.powi(h) * 2.0_f64.powi(e - h)
}

#[cfg(test)]
mod tests {
    #[test]
    fn column_scaled_matrices_are_regular() {
        let m = Matrix::new(vec![vec![1e-20, 1.], vec![1e-20, 2.]]).unwrap();
        let det = m.determinant().unwrap();
        assert!((det / 1e-20 - 1.0).abs() < 1e-12, "{det}");
        let inv = m.inverse().unwrap();
        assert!((inv.data[0][0] * 1e-20 - 2.0).abs() < 1e-9 && (inv.data[1][0] + 1.0).abs() < 1e-9);
        let x = 1e-9;
        let v = Matrix::new(vec![
            vec![1., x, x * x],
            vec![1., 2. * x, 4. * x * x],
            vec![1., 3. * x, 9. * x * x],
        ])
        .unwrap();
        let det = v.determinant().unwrap();
        assert!((det / 2e-27 - 1.0).abs() < 1e-6, "{det}");
        assert!(v.inverse().is_ok());
        let near = Matrix::new(vec![vec![1., 1.], vec![1., 1. + 1e-15]]).unwrap();
        assert!(near.determinant().unwrap() != 0.0);
        assert!(near.inverse().is_ok());
    }
    #[test]
    fn near_singular_is_singular() {
        let m = Matrix::new(vec![vec![1., 2., 3.], vec![4., 5., 6.], vec![7., 8., 9.]]).unwrap();
        assert!(m.inverse().is_err());
        assert_eq!(m.determinant().unwrap(), 0.0);
    }
    use super::*;
    #[test]
    fn trace_handles_intermediate_overflow() {
        let matrix = Matrix::new(vec![
            vec![1e308, 0.0, 0.0],
            vec![0.0, 1e308, 0.0],
            vec![0.0, 0.0, -1e308],
        ])
        .unwrap();
        assert_eq!(matrix.trace().unwrap(), 1e308);
        let overflow = Matrix::new(vec![vec![1e308, 0.0], vec![0.0, 1e308]]).unwrap();
        assert!(overflow.trace().is_err());
    }

    #[test]
    fn nearly_symmetric_rotation_retains_its_complex_eigenvalues() {
        for coupling in [1e-13, 1e-200] {
            let matrix = Matrix::new(vec![vec![1.0, coupling], vec![-coupling, 1.0]]).unwrap();
            let values = matrix.eigenvalues_general().unwrap();
            assert_eq!(
                values.iter().map(|v| v.0).collect::<Vec<_>>(),
                vec![1.0, 1.0]
            );
            assert!((values[0].1 / coupling + 1.0).abs() < 1e-12);
            assert!((values[1].1 / coupling - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn pivot_inverse_and_solve() {
        let a = Matrix::new(vec![vec![0., 2.], vec![1., 3.]]).unwrap();
        assert_eq!(a.determinant().unwrap(), -2.);
        let identity = a.multiply(&a.inverse().unwrap()).unwrap();
        assert_eq!(identity, Matrix::identity(2).unwrap());
        assert_eq!(a.power(0).unwrap(), identity);
    }
    #[test]
    fn reduction_selection_and_blocks() {
        let a = Matrix::new(vec![vec![1., 2., 3.], vec![2., 4., 6.]]).unwrap();
        assert_eq!(a.rank(1e-10).unwrap(), 1);
        assert_eq!(
            a.rref(1e-10).unwrap().data(),
            &[vec![1., 2., 3.], vec![0., 0., 0.]]
        );
        assert_eq!(
            a.select(Some(&[2]), Some(&[3, 1])).unwrap().data(),
            &[vec![6., 2.]]
        );
        assert!(a.select(Some(&[0]), None).is_err());
        let id = Matrix::identity(2).unwrap();
        let block =
            Matrix::block(vec![vec![id.clone(), id.clone()], vec![id.clone(), id]]).unwrap();
        assert_eq!((block.rows(), block.cols()), (4, 4));
        assert_eq!(
            Matrix::new(vec![vec![0., -1.], vec![1., 0.]])
                .unwrap()
                .transform_point(&[2., 3.])
                .unwrap(),
            vec![-3., 2.]
        );
    }
    #[test]
    fn reject_invalid() {
        assert!(Matrix::new(vec![vec![1.], vec![]]).is_err());
        assert!(Matrix::new(vec![vec![f64::NAN]]).is_err());
        assert!(
            Matrix::new(vec![vec![1., 2.], vec![2., 4.]])
                .unwrap()
                .inverse()
                .is_err()
        );
        assert!(serde_json::from_str::<Matrix>("[[1],[2,3]]").is_err());
    }

    #[test]
    fn adjugate_and_symmetric_eigenvectors_are_consistent() {
        let a = Matrix::new(vec![vec![2., 1.], vec![1., 2.]]).unwrap();
        assert_eq!(
            a.adjugate().unwrap().data(),
            &[vec![2., -1.], vec![-1., 2.]]
        );
        let (values, vectors) = a.symmetric_eigen().unwrap();
        assert!((values[0] - 1.).abs() < 1e-12);
        assert!((values[1] - 3.).abs() < 1e-12);
        let diagonal = vectors
            .transpose()
            .multiply(&a)
            .unwrap()
            .multiply(&vectors)
            .unwrap();
        assert!((diagonal.data()[0][0] - values[0]).abs() < 1e-12);
        assert!(diagonal.data()[0][1].abs() < 1e-12);
        assert!(
            Matrix::new(vec![vec![1., 2.], vec![0., 1.]])
                .unwrap()
                .symmetric_eigen()
                .is_err()
        );
        let singular = Matrix::new(vec![vec![1., 2.], vec![2., 4.]]).unwrap();
        assert_eq!(
            singular
                .multiply(&singular.adjugate().unwrap())
                .unwrap()
                .data(),
            &[vec![0., 0.], vec![0., 0.]]
        );
        let tiny = Matrix::new(vec![vec![2e-20, 1e-20], vec![1e-20, 2e-20]]).unwrap();
        let (tiny_values, _) = tiny.symmetric_eigen().unwrap();
        assert!((tiny_values[0] / 1e-20 - 1.0).abs() < 1e-12);
        assert!((tiny_values[1] / 1e-20 - 3.0).abs() < 1e-12);
        let huge = Matrix::new(vec![vec![2e200, 1e200], vec![1e200, 2e200]])
            .unwrap()
            .adjugate()
            .unwrap();
        assert!((huge.data()[0][0] / 2e200 - 1.0).abs() < 1e-12);
        assert!((huge.data()[0][1] / -1e200 - 1.0).abs() < 1e-12);
    }

    #[test]
    fn nonsymmetric_eigensystems_cover_real_complex_repeated_and_scaled_cases() {
        let dense =
            Matrix::new(vec![vec![0., 0., 6.], vec![1., 0., -11.], vec![0., 1., 6.]]).unwrap();
        let dense_values = dense.eigenvalues_general().unwrap();
        for (actual, expected) in dense_values.iter().zip([1.0, 2.0, 3.0]) {
            assert!((actual.0 - expected).abs() < 1e-8 && actual.1.abs() < 1e-8);
        }
        let dense_vectors = dense.eigenvectors_general().unwrap();
        for (lambda, v) in dense_values.iter().zip(dense_vectors) {
            for row in 0..3 {
                let lhs = (0..3).fold(C::default(), |s, col| {
                    s.add(C::new(dense.data[row][col], 0.).mul(C::new(v[col].0, v[col].1)))
                });
                let rhs = C::new(lambda.0, lambda.1).mul(C::new(v[row].0, v[row].1));
                assert!(lhs.sub(rhs).abs() < 1e-7);
            }
        }
        let quartic = Matrix::new(vec![
            vec![0., 0., 0., -2.],
            vec![1., 0., 0., 3.],
            vec![0., 1., 0., -3.],
            vec![0., 0., 1., 3.],
        ])
        .unwrap();
        let quartic_values = quartic.eigenvalues_general().unwrap();
        assert_eq!(quartic_values.len(), 4);
        for expected in [(1., 0.), (2., 0.), (0., -1.), (0., 1.)] {
            assert!(
                quartic_values
                    .iter()
                    .any(|actual| (actual.0 - expected.0).abs() < 1e-8
                        && (actual.1 - expected.1).abs() < 1e-8)
            );
        }
        for (lambda, v) in quartic_values
            .iter()
            .zip(quartic.eigenvectors_general().unwrap())
        {
            for row in 0..4 {
                let lhs = (0..4).fold(C::default(), |s, col| {
                    s.add(C::new(quartic.data[row][col], 0.).mul(C::new(v[col].0, v[col].1)))
                });
                let rhs = C::new(lambda.0, lambda.1).mul(C::new(v[row].0, v[row].1));
                assert!(lhs.sub(rhs).abs() < 1e-6);
            }
        }
        let scaled4 = Matrix::new(
            quartic
                .data
                .iter()
                .map(|r| r.iter().map(|x| x * 1e150).collect())
                .collect(),
        )
        .unwrap();
        let scaled_values = scaled4.eigenvalues_general().unwrap();
        assert!(
            scaled_values
                .iter()
                .any(|z| (z.0 / 1e150 - 1.).abs() < 1e-8 && z.1.abs() < 1e-8)
        );
        let a = Matrix::new(vec![vec![1., 2., 0.], vec![0., 3., 4.], vec![0., 0., -2.]]).unwrap();
        let values = a.eigenvalues_general().unwrap();
        assert_eq!(values, vec![(-2., 0.), (1., 0.), (3., 0.)]);
        let vectors = a.eigenvectors_general().unwrap();
        for (lambda, v) in values.iter().zip(vectors) {
            let (lr, li) = *lambda;
            for row in 0..3 {
                let mut av = C::default();
                for col in 0..3 {
                    av = av.add(C::new(a.data[row][col], 0.).mul(C::new(v[col].0, v[col].1)));
                }
                let lv = C::new(lr, li).mul(C::new(v[row].0, v[row].1));
                assert!(av.sub(lv).abs() < 1e-7);
            }
        }
        let rotation = Matrix::new(vec![vec![0., -1.], vec![1., 0.]]).unwrap();
        let complex = rotation.eigenvalues_general().unwrap();
        assert_eq!(complex.len(), 2);
        assert!((complex[0].0).abs() < 1e-8 && (complex[1].0).abs() < 1e-8);
        assert!((complex[0].1.abs() - 1.).abs() < 1e-8 && (complex[1].1.abs() - 1.).abs() < 1e-8);
        let mixed =
            Matrix::new(vec![vec![0., -1., 2.], vec![1., 0., 3.], vec![0., 0., 4.]]).unwrap();
        let mixed_values = mixed.eigenvalues_general().unwrap();
        assert!(
            mixed_values
                .iter()
                .any(|z| z.0.abs() < 1e-7 && (z.1.abs() - 1.).abs() < 1e-7)
        );
        let mixed_vectors = mixed.eigenvectors_general().unwrap();
        for (lambda, v) in mixed_values.iter().zip(mixed_vectors) {
            for row in 0..3 {
                let lhs = (0..3).fold(C::default(), |s, col| {
                    s.add(C::new(mixed.data[row][col], 0.).mul(C::new(v[col].0, v[col].1)))
                });
                let rhs = C::new(lambda.0, lambda.1).mul(C::new(v[row].0, v[row].1));
                assert!(lhs.sub(rhs).abs() < 1e-6);
            }
        }
        let repeated =
            Matrix::new(vec![vec![2., 1., 0.], vec![0., 2., 0.], vec![0., 0., 2.]]).unwrap();
        assert_eq!(repeated.eigenvalues_general().unwrap(), vec![(2., 0.); 3]);
        let scaled = Matrix::new(vec![vec![0., -1e150], vec![1e150, 0.]]).unwrap();
        assert!((scaled.eigenvalues_general().unwrap()[1].1.abs() / 1e150 - 1.).abs() < 1e-8);
    }
}

#[cfg(test)]
mod acceleration_tests {
    use super::*;
    #[test]
    fn parallel_products_preserve_f64_dot_product_order() {
        let n = 80;
        let a = Matrix::new(
            (0..n)
                .map(|i| (0..n).map(|j| ((i * n + j) as f64).sin()).collect())
                .collect(),
        )
        .unwrap();
        let result = a.multiply(&a).unwrap();
        for i in 0..n {
            for j in 0..n {
                let expected: f64 = (0..n).map(|k| a.data[i][k] * a.data[k][j]).sum();
                assert_eq!(result.data[i][j].to_bits(), expected.to_bits());
            }
        }
    }
}
