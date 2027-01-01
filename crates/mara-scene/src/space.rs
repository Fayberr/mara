//! 3D pictures as data: what a renderer needs to draw one, with any shader.

use crate::{Image, RectOp, Shape};
use mara_types::{Affine, Color, SharedStr};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn unique() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Stable identity of a 3D picture whose content changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpaceId(u64);

impl SpaceId {
    /// A new one that no other picture of this process has.
    pub fn unique() -> Self {
        Self(unique())
    }
}

/// Code that draws meshes. Vertices and instances are plain numbers; `vertex` and `instance` say
/// how many of them (1 to 4) each `@location` takes, vertices first.
///
/// ```
/// use mara_scene::SpaceShader;
///
/// // A position, and a color for each instance.
/// let shader = SpaceShader {
///     wgsl: "
///         struct Out { @builtin(position) at: vec4<f32>, @location(0) color: vec4<f32> }
///         @vertex fn vs_main(@location(0) at: vec3<f32>, @location(1) color: vec4<f32>) -> Out {
///             return Out(vec4<f32>(at, 1.0), color);
///         }
///         @fragment fn fs_main(in: Out) -> @location(0) vec4<f32> { return in.color; }
///     ".into(),
///     vertex: &[3],
///     instance: &[4],
/// };
/// assert_eq!(shader.strides(), (3, 4));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpaceShader {
    /// `vs_main` and `fs_main`, and `vs_depth` if it is used in a [`SpaceDepth`].
    pub wgsl: SharedStr,
    pub vertex: &'static [u8],
    pub instance: &'static [u8],
}

impl SpaceShader {
    /// Numbers of one vertex and of one instance.
    pub fn strides(&self) -> (usize, usize) {
        let sum = |parts: &[u8]| parts.iter().map(|&n| usize::from(n)).sum();
        (sum(self.vertex), sum(self.instance))
    }
}

/// Why the numbers of a mesh were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceMeshError {
    /// No whole number of vertices.
    Vertices { numbers: usize, stride: usize },
    /// Not three indices per triangle.
    Triangles { indices: usize },
    /// An index past the last vertex.
    Index { index: u32, vertices: usize },
    /// More than a graphics card takes in one buffer.
    TooLarge,
}

impl fmt::Display for SpaceMeshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vertices { numbers, stride } => {
                write!(f, "{numbers} numbers are no whole vertices of {stride}")
            }
            Self::Triangles { indices } => write!(f, "{indices} indices are no whole triangles"),
            Self::Index { index, vertices } => {
                write!(f, "index {index} is past the last of {vertices} vertices")
            }
            Self::TooLarge => f.write_str("a mesh may have at most 256 MiB"),
        }
    }
}

impl std::error::Error for SpaceMeshError {}

/// Triangles that never change. Front faces run counterclockwise. Equal ids mean equal triangles,
/// so renderers upload a mesh once.
#[derive(Debug)]
pub struct SpaceMesh {
    id: u64,
    stride: usize,
    vertices: Box<[f32]>,
    indices: Box<[u32]>,
}

impl SpaceMesh {
    /// `stride` numbers for each vertex, three indices for each triangle.
    pub fn new(
        stride: usize,
        vertices: impl Into<Box<[f32]>>,
        indices: impl Into<Box<[u32]>>,
    ) -> Result<Self, SpaceMeshError> {
        const LIMIT: usize = 64 * 1024 * 1024;
        let (vertices, indices) = (vertices.into(), indices.into());
        let numbers = vertices.len();
        if stride == 0 || !numbers.is_multiple_of(stride) {
            return Err(SpaceMeshError::Vertices { numbers, stride });
        }
        if !indices.len().is_multiple_of(3) {
            return Err(SpaceMeshError::Triangles {
                indices: indices.len(),
            });
        }
        if numbers > LIMIT || indices.len() > LIMIT {
            return Err(SpaceMeshError::TooLarge);
        }
        let count = numbers / stride;
        if let Some(&index) = indices.iter().find(|&&i| i as usize >= count) {
            return Err(SpaceMeshError::Index {
                index,
                vertices: count,
            });
        }
        Ok(Self {
            id: unique(),
            stride,
            vertices,
            indices,
        })
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    pub fn vertices(&self) -> &[f32] {
        &self.vertices
    }

    pub fn indices(&self) -> &[u32] {
        &self.indices
    }
}

/// One mesh, drawn once or many times with one shader.
#[derive(Clone, Debug)]
pub struct SpaceDraw {
    pub shader: Arc<SpaceShader>,
    pub mesh: Arc<SpaceMesh>,
    /// Bindings 1 to 3. A missing one reads as white.
    pub images: [Option<Image>; 3],
    /// Where its first instance starts in [`Space::instances`].
    pub first: u32,
    /// How many instances follow each other there.
    pub count: u32,
    /// Lays its premultiplied color over what is there and hides nothing behind it. Such draws
    /// have to come last, far ones first.
    pub see_through: bool,
    /// Draws back faces too.
    pub two_sided: bool,
}

/// A square map of how far a light sees, drawn first with `vs_depth` and read at binding 4.
#[derive(Clone, Debug)]
pub struct SpaceDepth {
    /// Pixels a side.
    pub size: u32,
    /// Binding 0 while it is drawn.
    pub globals: Arc<[f32]>,
    pub draws: Vec<SpaceDraw>,
}

/// One 3D picture, complete. See the chapter on 3D pictures in `docs/ARCHITECTURE.md`.
#[derive(Clone, Debug)]
pub struct Space {
    pub id: SpaceId,
    /// Changes with every new content of `id`. Equal numbers mean equal pixels.
    pub revision: u64,
    /// Device pixels.
    pub size: (u32, u32),
    /// What the picture is filled with first, usually transparent.
    pub clear: Color,
    /// Binding 0: what all draws share.
    pub globals: Arc<[f32]>,
    /// The numbers of every instance.
    pub instances: Arc<[f32]>,
    pub depth: Option<SpaceDepth>,
    pub draws: Vec<SpaceDraw>,
}

/// Places a 3D picture in a scene.
#[derive(Clone, Debug)]
pub struct SpaceOp {
    pub space: Arc<Space>,
    /// The picture is stretched over this; its own size avoids blur.
    pub dest: Shape,
    pub opacity: f32,
    pub transform: Affine,
}

impl SpaceOp {
    pub fn new(space: Arc<Space>, dest: impl Into<Shape>) -> Self {
        Self {
            space,
            dest: dest.into(),
            opacity: 1.0,
            transform: Affine::IDENTITY,
        }
    }

    /// The gray box a renderer draws that cannot draw the picture, so that nobody is left
    /// wondering about a hole.
    pub fn plain(&self) -> RectOp {
        let gray = Color::new(0.5, 0.5, 0.5, 0.35 * self.opacity.clamp(0.0, 1.0));
        let mut rect = RectOp::new(self.dest, gray);
        rect.transform = self.transform;
        rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mesh_refuses_numbers_that_do_not_fit() {
        let three = [0.0; 9];
        assert!(SpaceMesh::new(3, three, [0, 1, 2]).is_ok());
        let error =
            |result: Result<SpaceMesh, SpaceMeshError>| result.expect_err("refused").to_string();
        assert!(error(SpaceMesh::new(4, three, [0, 1, 2])).contains("whole vertices"));
        assert!(error(SpaceMesh::new(0, three, [0, 1, 2])).contains("whole vertices"));
        assert!(error(SpaceMesh::new(3, three, [0, 1])).contains("whole triangles"));
        assert!(error(SpaceMesh::new(3, three, [0, 1, 3])).contains("index 3"));
    }
}
