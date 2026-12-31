// SPDX-License-Identifier: GPL-2.0-or-later
//! `d3dx9_43`: das Rechnen mit Matrizen aus der alten Hilfsbibliothek zu Direct3D 9. Windows bringt sie nicht mit, die WPF von Wine Mono
//! setzt sie aber voraus. Hier steht nur, was WPF braucht. Bringt ein Programm seine eigene mit, gilt die.
//!
//! Vektoren sind Zeilen und stehen links, `out` darf überall auch eine der Eingaben sein und kommt als Ergebnis zurück.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]

#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn sin(x: f64) -> f64;
    fn cos(x: f64) -> f64;
}

/// D3DERR_INVALIDCALL
const INVALID: u32 = 0x8876_086c;
const NOT_IMPLEMENTED: u32 = 0x8000_4001;
type Matrix = [[f32; 4]; 4];
type Vector = [f32; 3];
const ONE: Matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Als Befehl des Prozessors, die C-Bibliothek bräuchte Rust sonst unter einem Namen, den nicht jede hat.
fn root(value: f32) -> f32 {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;
    unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(value))) }
}
unsafe fn give<T>(out: *mut T, value: T) -> *mut T {
    out.write_unaligned(value);
    out
}
fn product(a: &Matrix, b: &Matrix) -> Matrix {
    a.map(|row| core::array::from_fn(|x| (0..4).map(|i| row[i] * b[i][x]).sum()))
}
fn turned(m: &Matrix) -> Matrix {
    core::array::from_fn(|y| core::array::from_fn(|x| m[x][y]))
}
fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: &Vector, b: &Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn length(v: &[f32]) -> f32 {
    root(dot(v, v))
}
/// Ohne Länge bleibt alles null.
fn unit(v: Vector) -> Vector {
    let length = length(&v);
    if length == 0.0 { [0.0; 3] } else { v.map(|value| value / length) }
}
/// Unterdeterminante ohne diese Zeile und Spalte, mit Vorzeichen
fn cofactor(m: &Matrix, y: usize, x: usize) -> f32 {
    let part: [Vector; 3] = core::array::from_fn(|i| core::array::from_fn(|j| m[i + usize::from(i >= y)][j + usize::from(j >= x)]));
    let value = dot(&part[0], &cross(&part[1], &part[2]));
    if (x + y) % 2 == 0 { value } else { -value }
}
fn determinant(m: &Matrix) -> f32 {
    (0..4).map(|x| m[0][x] * cofactor(m, 0, x)).sum()
}
/// `(x, y, z, last)` mal Matrix
fn applied(v: &Vector, last: f32, m: &Matrix) -> [f32; 4] {
    product(&[[v[0], v[1], v[2], last]; 4], m)[0]
}

#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixMultiply(out: *mut Matrix, a: *const Matrix, b: *const Matrix) -> *mut Matrix {
    give(out, product(&a.read_unaligned(), &b.read_unaligned()))
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixMultiplyTranspose(out: *mut Matrix, a: *const Matrix, b: *const Matrix) -> *mut Matrix {
    give(out, turned(&product(&a.read_unaligned(), &b.read_unaligned())))
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixTranspose(out: *mut Matrix, m: *const Matrix) -> *mut Matrix {
    give(out, turned(&m.read_unaligned()))
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixDeterminant(m: *const Matrix) -> f32 {
    determinant(&m.read_unaligned())
}
/// Gibt es keine Umkehrung, kommt null zurück, und `out` bleibt, wie es war.
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixInverse(out: *mut Matrix, size: *mut f32, m: *const Matrix) -> *mut Matrix {
    let m = m.read_unaligned();
    let all = determinant(&m);
    if !size.is_null() {
        size.write_unaligned(all);
    }
    if all == 0.0 {
        return core::ptr::null_mut();
    }
    give(out, core::array::from_fn(|y| core::array::from_fn(|x| cofactor(&m, x, y) / all)))
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixScaling(out: *mut Matrix, x: f32, y: f32, z: f32) -> *mut Matrix {
    let mut m = ONE;
    (m[0][0], m[1][1], m[2][2]) = (x, y, z);
    give(out, m)
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixTranslation(out: *mut Matrix, x: f32, y: f32, z: f32) -> *mut Matrix {
    let mut m = ONE;
    m[3] = [x, y, z, 1.0];
    give(out, m)
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixRotationZ(out: *mut Matrix, angle: f32) -> *mut Matrix {
    let (sine, cosine) = (sin(angle.into()) as f32, cos(angle.into()) as f32);
    let mut m = ONE;
    (m[0][0], m[0][1], m[1][0], m[1][1]) = (cosine, sine, -sine, cosine);
    give(out, m)
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixRotationAxis(out: *mut Matrix, axis: *const Vector, angle: f32) -> *mut Matrix {
    let axis = unit(axis.read_unaligned());
    let (sine, cosine) = (sin(angle.into()) as f32, cos(angle.into()) as f32);
    let mut m = ONE;
    for y in 0..3 {
        for x in 0..3 {
            m[y][x] = axis[y] * axis[x] * (1.0 - cosine);
        }
        let (next, last) = ((y + 1) % 3, (y + 2) % 3);
        m[y][y] += cosine;
        m[y][next] += axis[last] * sine;
        m[y][last] -= axis[next] * sine;
    }
    give(out, m)
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixRotationQuaternion(out: *mut Matrix, turn: *const [f32; 4]) -> *mut Matrix {
    let [x, y, z, w] = turn.read_unaligned();
    give(out, [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w), 0.0],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w), 0.0],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y), 0.0],
        ONE[3],
    ])
}
/// Von `eye` nach `at` gesehen, die z-Achse zeigt zum Betrachter.
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixLookAtRH(out: *mut Matrix, eye: *const Vector, at: *const Vector, up: *const Vector) -> *mut Matrix {
    let (eye, at) = (eye.read_unaligned(), at.read_unaligned());
    let z = unit(core::array::from_fn(|i| eye[i] - at[i]));
    let x = unit(cross(&up.read_unaligned(), &z));
    let y = cross(&z, &x);
    let line = |i: usize| [x[i], y[i], z[i], 0.0];
    give(out, [line(0), line(1), line(2), [-dot(&x, &eye), -dot(&y, &eye), -dot(&z, &eye), 1.0]])
}
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixOrthoRH(out: *mut Matrix, width: f32, height: f32, near: f32, far: f32) -> *mut Matrix {
    let mut m = ONE;
    (m[0][0], m[1][1], m[2][2], m[3][2]) = (2.0 / width, 2.0 / height, 1.0 / (near - far), near / (near - far));
    give(out, m)
}
/// Zerlegt in Vergrößern, Drehen (x, y, z, w) und Verschieben. Bei einer Spiegelung ist die längste Achse negativ.
#[bridge::export]
pub unsafe extern "system" fn D3DXMatrixDecompose(size: *mut Vector, turn: *mut [f32; 4], place: *mut Vector, m: *const Matrix) -> u32 {
    if size.is_null() || turn.is_null() || place.is_null() || m.is_null() {
        return INVALID;
    }
    let m = m.read_unaligned();
    let axes: [Vector; 3] = core::array::from_fn(|y| [m[y][0], m[y][1], m[y][2]]);
    let mut sizes = [length(&axes[0]), length(&axes[1]), length(&axes[2])];
    if sizes.contains(&0.0) {
        return INVALID;
    }
    if dot(&axes[0], &cross(&axes[1], &axes[2])) < 0.0 {
        let longest = (1..3).fold(0, |best, i| if sizes[i] > sizes[best] { i } else { best });
        sizes[longest] = -sizes[longest];
    }
    let r: [Vector; 3] = core::array::from_fn(|y| axes[y].map(|value| value / sizes[y]));
    // Durch die größte der vier Zahlen wird geteilt, so bleibt es genau.
    let squares = [1.0 + r[0][0] - r[1][1] - r[2][2], 1.0 - r[0][0] + r[1][1] - r[2][2], 1.0 - r[0][0] - r[1][1] + r[2][2], 1.0 + r[0][0] + r[1][1] + r[2][2]];
    let most = (0..4).fold(3, |best, i| if squares[i] > squares[best] { i } else { best });
    let (xy, xz, yz) = (r[0][1] + r[1][0], r[0][2] + r[2][0], r[1][2] + r[2][1]);
    let (xw, yw, zw) = (r[1][2] - r[2][1], r[2][0] - r[0][2], r[0][1] - r[1][0]);
    let parts = [[squares[0], xy, xz, xw], [xy, squares[1], yz, yw], [xz, yz, squares[2], zw], [xw, yw, zw, squares[3]]][most];
    let half = 0.5 / root(squares[most]);
    size.write_unaligned(sizes);
    turn.write_unaligned(parts.map(|part| part * half));
    place.write_unaligned([m[3][0], m[3][1], m[3][2]]);
    0
}
#[bridge::export]
pub unsafe extern "system" fn D3DXVec3Normalize(out: *mut Vector, v: *const Vector) -> *mut Vector {
    give(out, unit(v.read_unaligned()))
}
/// Ein Punkt: wird verschoben und zum Schluss durch w geteilt.
#[bridge::export]
pub unsafe extern "system" fn D3DXVec3TransformCoord(out: *mut Vector, v: *const Vector, m: *const Matrix) -> *mut Vector {
    let [x, y, z, w] = applied(&v.read_unaligned(), 1.0, &m.read_unaligned());
    give(out, [x / w, y / w, z / w])
}
/// Eine Richtung: wird nicht verschoben.
#[bridge::export]
pub unsafe extern "system" fn D3DXVec3TransformNormal(out: *mut Vector, v: *const Vector, m: *const Matrix) -> *mut Vector {
    let [x, y, z, _] = applied(&v.read_unaligned(), 0.0, &m.read_unaligned());
    give(out, [x, y, z])
}
#[bridge::export]
pub unsafe extern "system" fn D3DXVec4TransformArray(out: *mut [f32; 4], out_step: u32, v: *const [f32; 4], step: u32, m: *const Matrix, count: u32) -> *mut [f32; 4] {
    let m = m.read_unaligned();
    for i in 0..count as usize {
        let [x, y, z, w] = v.byte_add(i * step as usize).read_unaligned();
        out.byte_add(i * out_step as usize).write_unaligned(applied(&[x, y, z], w, &m));
    }
    out
}
#[bridge::export]
pub unsafe extern "system" fn D3DXComputeBoundingBox(first: *const Vector, count: u32, step: u32, least: *mut Vector, most: *mut Vector) -> u32 {
    if first.is_null() || least.is_null() || most.is_null() {
        return INVALID;
    }
    let (mut low, mut high) = (first.read_unaligned(), first.read_unaligned());
    for i in 1..count as usize {
        let point = first.byte_add(i * step as usize).read_unaligned();
        for axis in 0..3 {
            (low[axis], high[axis]) = (low[axis].min(point[axis]), high[axis].max(point[axis]));
        }
    }
    least.write_unaligned(low);
    most.write_unaligned(high);
    0
}

/// D3DCAPS9 als Zahlen, `None` ohne Gerät
unsafe fn abilities(device: u64) -> Option<[u32; 76]> {
    let mut all = [0u32; 76];
    if device == 0 {
        return None;
    }
    // IDirect3DDevice9::GetDeviceCaps
    let status = bridge::call!(com::address(device, 7); unsafe extern "system" fn(u64, *mut [u32; 76]) -> u32; device, &mut all);
    (status == 0).then_some(all)
}
/// Die beste Fassung für Punktprogramme, die diese Grafikkarte ausführt
#[bridge::export]
pub unsafe extern "system" fn D3DXGetPixelShaderProfile(device: u64) -> *const u8 {
    let Some(all) = abilities(device) else { return core::ptr::null() };
    // PS20Caps: Fähigkeiten, Tiefe, Zwischenspeicher
    let (can, room) = (all[66], all[68]);
    match all[51] & 0xffff {
        0x101 => c"ps_1_1",
        0x102 => c"ps_1_2",
        0x103 => c"ps_1_3",
        0x104 => c"ps_1_4",
        0x200 if room >= 22 && can & 0x1f == 0x1f => c"ps_2_a",
        0x200 if room >= 32 && can & 0x10 != 0 => c"ps_2_b",
        0x200 => c"ps_2_0",
        0x300 => c"ps_3_0",
        _ => return core::ptr::null(),
    }.as_ptr().cast()
}
/// Dasselbe für Eckenprogramme
#[bridge::export]
pub unsafe extern "system" fn D3DXGetVertexShaderProfile(device: u64) -> *const u8 {
    let Some(all) = abilities(device) else { return core::ptr::null() };
    match all[49] & 0xffff {
        0x101 => c"vs_1_1",
        0x200 if all[64] >= 13 && all[63] >= 24 && all[62] & 1 != 0 => c"vs_2_a",
        0x200 => c"vs_2_0",
        0x300 => c"vs_3_0",
        _ => return core::ptr::null(),
    }.as_ptr().cast()
}
/// Einen Übersetzer für HLSL gibt es noch nicht. WPF braucht ihn nur, wenn eine Grafikkarte zeichnet.
#[bridge::export]
pub unsafe extern "system" fn D3DXCompileShader(_source: *const u8, _length: u32, _defines: u64, _include: u64, _name: *const u8, _profile: *const u8,
    _flags: u32, shader: *mut nt::Word, errors: *mut nt::Word, table: *mut nt::Word) -> u32 {
    for out in [shader, errors, table].into_iter().filter(|out| !out.is_null()) {
        out.write_unaligned(0);
    }
    NOT_IMPLEMENTED
}
