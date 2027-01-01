//! Shapes: the app's own triangles and a few made ones.

use crate::math::{Around, Vec3};
use mara_scene::{SpaceMesh, SpaceMeshError};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

/// Numbers of one vertex: place, normal, place in the picture.
pub(crate) const STRIDE: usize = 8;
/// With the direction pictures run in and a color.
#[cfg(feature = "gltf")]
pub(crate) const RICH: usize = 16;
/// With four bones and how much each of them counts.
#[cfg(feature = "gltf")]
pub(crate) const SKINNED: usize = 24;

/// One corner of a triangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub at: Vec3,
    /// Where the surface faces here, which decides how light falls on it.
    pub normal: Vec3,
    /// The place in the picture of the material: `(0, 0)` is its top left, `(1, 1)` its bottom
    /// right, and it repeats beyond.
    pub uv: (f32, f32),
}

/// Triangles that many nodes can share. Clones are the same mesh, which is kept on the graphics
/// card once.
///
/// ```
/// use mara_3d::Mesh;
///
/// // A pyramid from five points; each face is flat.
/// let pyramid = Mesh::from_points(
///     &[(-1.0, 0.0, 1.0), (1.0, 0.0, 1.0), (1.0, 0.0, -1.0), (-1.0, 0.0, -1.0), (0.0, 1.5, 0.0)],
///     &[[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4], [0, 3, 2], [0, 2, 1]],
/// );
/// assert!(pyramid.is_ok());
/// ```
#[derive(Clone, Debug)]
pub struct Mesh {
    pub(crate) data: Arc<SpaceMesh>,
    pub(crate) around: Around,
}

/// The same triangles, not equal ones.
impl PartialEq for Mesh {
    fn eq(&self, other: &Self) -> bool {
        self.data.id() == other.data.id()
    }
}

impl Mesh {
    /// Three indices for each triangle, counterclockwise seen from the front.
    pub fn new(
        vertices: impl AsRef<[Vertex]>,
        indices: impl Into<Box<[u32]>>,
    ) -> Result<Self, SpaceMeshError> {
        let vertices = vertices.as_ref();
        let mut around = Around::NOTHING;
        let mut numbers = Vec::with_capacity(vertices.len() * STRIDE);
        for v in vertices {
            around.add(v.at);
            numbers.extend(v.at.array());
            numbers.extend(v.normal.array());
            numbers.extend([v.uv.0, v.uv.1]);
        }
        Ok(Self {
            data: Arc::new(SpaceMesh::new(STRIDE, numbers, indices)?),
            around,
        })
    }

    /// `stride` numbers for each vertex, which start with its place.
    #[cfg(feature = "gltf")]
    pub(crate) fn from_numbers(
        stride: usize,
        numbers: Vec<f32>,
        indices: impl Into<Box<[u32]>>,
    ) -> Result<Self, SpaceMeshError> {
        let mut around = Around::NOTHING;
        for v in numbers.chunks_exact(stride) {
            around.add(Vec3::new(v[0], v[1], v[2]));
        }
        Ok(Self {
            data: Arc::new(SpaceMesh::new(stride, numbers, indices)?),
            around,
        })
    }

    /// Flat triangles between points, counterclockwise seen from the front. Pictures lie on it
    /// by x and y.
    pub fn from_points<P: Into<Vec3> + Copy>(
        points: &[P],
        triangles: &[[u32; 3]],
    ) -> Result<Self, SpaceMeshError> {
        let mut vertices = Vec::with_capacity(triangles.len() * 3);
        for &index in triangles.iter().flatten() {
            let point = points.get(index as usize).ok_or(SpaceMeshError::Index {
                index,
                vertices: points.len(),
            })?;
            let at: Vec3 = (*point).into();
            vertices.push(Vertex {
                at,
                normal: Vec3::Y,
                uv: (at.x, -at.y),
            });
        }
        for corner in vertices.as_chunks_mut::<3>().0 {
            let (a, b) = (corner[1].at - corner[0].at, corner[2].at - corner[0].at);
            let normal = a.cross(b).unit_or(Vec3::Y);
            corner.iter_mut().for_each(|v| v.normal = normal);
        }
        let count = vertices.len() as u32;
        Self::new(vertices, (0..count).collect::<Vec<_>>())
    }

    /// How many triangles it has.
    pub fn triangles(&self) -> usize {
        self.data.indices().len() / 3
    }

    /// The smallest and the largest corner of the box around it.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        if self.around.is_empty() {
            return (Vec3::ZERO, Vec3::ZERO);
        }
        (self.around.min, self.around.max)
    }

    /// A box around the middle, `size` from side to side. Each side shows the whole picture.
    pub fn cube(size: impl Into<Vec3>) -> Self {
        let half = size.into() * 0.5;
        let axis = [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let mut build = Build::default();
        for (normal, right) in [
            (axis[2], axis[0]),
            (-axis[2], -axis[0]),
            (axis[0], -axis[2]),
            (-axis[0], axis[2]),
            (axis[1], axis[0]),
            (-axis[1], axis[0]),
        ] {
            let up = normal.cross(right);
            build.grid(1, 1, |u, v| Vertex {
                at: (normal + right * (u * 2.0 - 1.0) + up * (1.0 - v * 2.0)).times(half),
                normal,
                uv: (u, v),
            });
        }
        build.done()
    }

    /// A ball around the middle. The picture goes around it once, its top at the top.
    pub fn ball(radius: f32) -> Self {
        let mut build = Build::default();
        build.grid(64, 32, |u, v| {
            let (sin, cos) = (u * TAU).sin_cos();
            let (out, up) = (v * PI).sin_cos();
            // Exactly on the axis at both ends.
            let out = if v == 0.0 || v == 1.0 { 0.0 } else { out };
            let normal = Vec3::new(-cos * out, up, sin * out);
            Vertex {
                at: normal * radius,
                normal,
                uv: (u, v),
            }
        });
        build.done()
    }

    /// A flat rectangle lying in the middle and facing up, `width` along x and `depth` along z.
    pub fn plane(width: f32, depth: f32) -> Self {
        let mut build = Build::default();
        build.grid(1, 1, |u, v| Vertex {
            at: Vec3::new((u - 0.5) * width, 0.0, (v - 0.5) * depth),
            normal: Vec3::Y,
            uv: (u, v),
        });
        build.done()
    }

    /// An upright cylinder around the middle, closed at both ends.
    pub fn cylinder(radius: f32, height: f32) -> Self {
        const PARTS: u32 = 128;
        let mut build = Build::default();
        let round = |u: f32| {
            let (sin, cos) = (u * TAU).sin_cos();
            Vec3::new(-cos, 0.0, sin)
        };
        build.grid(PARTS, 1, |u, v| Vertex {
            at: round(u) * radius + Vec3::Y * (height * (0.5 - v)),
            normal: round(u),
            uv: (u, v),
        });
        for side in [1.0_f32, -1.0] {
            let middle = build.vertices.len() as u32;
            let normal = Vec3::Y * side;
            let at = normal * (height * 0.5);
            build.vertices.push(Vertex {
                at,
                normal,
                uv: (0.5, 0.5),
            });
            for part in 0..=PARTS {
                let out = round(part as f32 / PARTS as f32);
                build.vertices.push(Vertex {
                    at: at + out * radius,
                    normal,
                    uv: (0.5 + out.x * 0.5, 0.5 + out.z * side * 0.5),
                });
                if part > 0 {
                    let (a, b) = (middle + part, middle + part + 1);
                    let (a, b) = if side > 0.0 { (a, b) } else { (b, a) };
                    build.indices.extend([middle, a, b]);
                }
            }
        }
        build.done()
    }
}

#[derive(Default)]
struct Build {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Build {
    /// A sheet of `columns` by `rows` cells; `u` runs right and `v` down, seen from the front.
    fn grid(&mut self, columns: u32, rows: u32, vertex: impl Fn(f32, f32) -> Vertex) {
        let first = self.vertices.len() as u32;
        for row in 0..=rows {
            for column in 0..=columns {
                self.vertices.push(vertex(
                    column as f32 / columns as f32,
                    row as f32 / rows as f32,
                ));
            }
        }
        let wide = columns + 1;
        for row in 0..rows {
            for column in 0..columns {
                let a = first + row * wide + column;
                let (b, c, d) = (a + 1, a + wide, a + wide + 1);
                // Cells that end in one point, as at the ends of a ball, have one triangle.
                let apart =
                    |i: u32, j: u32| self.vertices[i as usize].at != self.vertices[j as usize].at;
                if apart(c, d) {
                    self.indices.extend([a, c, d]);
                }
                if apart(a, b) {
                    self.indices.extend([a, d, b]);
                }
            }
        }
    }

    fn done(self) -> Mesh {
        // The indices above name only vertices made before them.
        Mesh::new(self.vertices, self.indices).expect("a made mesh is whole")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle faces the way its normals do, and encloses the volume it should.
    fn volume(mesh: &Mesh) -> f32 {
        let corner = |i: u32| {
            let v = &mesh.data.vertices()[i as usize * STRIDE..][..STRIDE];
            (Vec3::new(v[0], v[1], v[2]), Vec3::new(v[3], v[4], v[5]))
        };
        let mut volume = 0.0;
        for t in mesh.data.indices().as_chunks::<3>().0 {
            let [(a, n), (b, m), (c, o)] = [t[0], t[1], t[2]].map(corner);
            let face = (b - a).cross(c - a);
            assert!(face.length() > 0.0, "a triangle without area");
            for normal in [n, m, o] {
                assert!((normal.length() - 1.0).abs() < 1e-5);
                assert!(face.dot(normal) > 0.0, "{face:?} {normal:?}");
            }
            volume += a.dot(b.cross(c)) / 6.0;
        }
        volume
    }

    #[test]
    fn made_shapes_are_closed_and_face_outward() {
        let close = |a: f32, b: f32, by: f32| assert!((a / b - 1.0).abs() < by, "{a} {b}");
        close(volume(&Mesh::cube((1.0, 2.0, 3.0))), 6.0, 1e-5);
        close(
            volume(&Mesh::ball(1.5)),
            4.0 / 3.0 * PI * 1.5_f32.powi(3),
            0.01,
        );
        close(volume(&Mesh::cylinder(0.5, 2.0)), PI * 0.5, 0.01);
        volume(&Mesh::plane(1.0, 1.0));
        assert_eq!(Mesh::cube(2.0).triangles(), 12);
        let half = Vec3::from(1.0);
        assert_eq!(Mesh::cube(2.0).bounds(), (-half, half));
    }

    #[test]
    fn points_give_flat_faces_and_wrong_ones_an_error() {
        let points = [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0)];
        let mesh = Mesh::from_points(&points, &[[0, 1, 2]]).expect("a triangle");
        assert_eq!(mesh.data.vertices()[3..6], [0.0, 0.0, 1.0]);
        let error = Mesh::from_points(&points, &[[0, 1, 3]]).expect_err("no point 3");
        assert!(error.to_string().contains("index 3"), "{error}");
    }
}
