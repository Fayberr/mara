//! The triangles of a file as meshes of a scene.

use super::buffers::Source;
use super::error::{Result, broken, unsupported};
use super::json::Value;
use crate::math::{Around, Vec3};
use crate::mesh::{Mesh, RICH, SKINNED, STRIDE};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
struct Corner {
    at: Vec3,
    normal: Vec3,
    uv: [f32; 2],
    tangent: [f32; 4],
    paint: [f32; 4],
    joints: [f32; 4],
    weights: [f32; 4],
}

/// What a material asks of the mesh it lies on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Wants {
    /// Which picture coordinates, and how they are moved: two rows.
    pub set: usize,
    pub moved: [[f32; 3]; 2],
    pub tangents: bool,
    /// More than place, normal and picture coordinates.
    pub rich: bool,
}

/// Another form of a shape: how far each corner moves, and its normal.
#[derive(Debug)]
pub(crate) struct Key {
    moves: Vec<(u32, Vec3, Vec3)>,
}

/// What a shape is bent from while it is played.
#[derive(Debug)]
pub(crate) struct Keys {
    rest: Mesh,
    keys: Vec<Key>,
}

impl Keys {
    pub fn count(&self) -> usize {
        self.keys.len()
    }

    /// The shape with this much of each key added.
    pub fn bent(&self, weights: &[f32]) -> Mesh {
        let data = &self.rest.data;
        let stride = data.stride();
        if weights.iter().all(|w| *w == 0.0) {
            return self.rest.clone();
        }
        let mut numbers = data.vertices().to_vec();
        for (key, &weight) in self.keys.iter().zip(weights) {
            if weight == 0.0 {
                continue;
            }
            for (corner, at, normal) in &key.moves {
                let to = &mut numbers[*corner as usize * stride..][..6];
                let by = at.array().into_iter().chain(normal.array());
                for (to, by) in to.iter_mut().zip(by) {
                    *to += by * weight;
                }
            }
        }
        // Normals may have any length: shaders bring them to 1.
        Mesh::from_numbers(stride, numbers, data.indices()).unwrap_or_else(|_| self.rest.clone())
    }
}

/// One part of a mesh.
#[derive(Clone, Debug)]
pub(super) struct Built {
    pub mesh: Mesh,
    pub keys: Option<Arc<Keys>>,
    /// The bones that bend it, and a box around what each of them moves.
    pub bones: Arc<[(u32, Around)]>,
    /// Some corner lets through what is behind.
    pub see_through: bool,
    /// Picture coordinates leave the picture, so it matters how it goes on there.
    pub beyond: bool,
}

/// Reads one part. `None` if it has points or lines instead of triangles.
pub(super) fn build(
    source: &Source,
    part: &Value,
    wants: Wants,
    skinned: bool,
) -> Result<Option<Built>> {
    if let Some(extensions) = part.get("extensions")
        && extensions.get("KHR_draco_mesh_compression").is_some()
    {
        return Err(unsupported(
            "meshes compressed with Draco; export it without compression",
        ));
    }
    let mode = part.index("mode")?.unwrap_or(4);
    if !(4..=6).contains(&mode) {
        return Ok(None);
    }
    let attributes = part
        .get("attributes")
        .ok_or_else(|| broken("a part of a mesh has no corners"))?;
    let Some(places) = attributes.index("POSITION")? else {
        return Ok(None);
    };
    let places = source.floats(places, 3)?;
    let count = places.len() / 3;
    source.charge(count as u64 * size_of::<Corner>() as u64)?;
    let mut corners: Vec<Corner> = places
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&at| Corner {
            at: at.into(),
            normal: Vec3::ZERO,
            uv: [0.0; 2],
            tangent: [1.0, 0.0, 0.0, 1.0],
            paint: [1.0; 4],
            joints: [0.0; 4],
            weights: [0.0; 4],
        })
        .collect();

    let read = |name: &str, wide: usize| -> Result<Option<Vec<f32>>> {
        let Some(index) = attributes.index(name)? else {
            return Ok(None);
        };
        let numbers = source.floats(index, wide)?;
        if numbers.len() / wide != count {
            return Err(broken(format!(
                "`{name}` does not fit the corners of its mesh"
            )));
        }
        Ok(Some(numbers))
    };
    let normals = read("NORMAL", 3)?;
    let has_normals = normals.is_some();
    each(&mut corners, normals.as_deref(), |c, n: [f32; 3]| {
        c.normal = n.into();
    });
    let mut beyond = false;
    let uv = read(&format!("TEXCOORD_{}", wants.set), 2)?;
    each(&mut corners, uv.as_deref(), |c, [u, v]: [f32; 2]| {
        c.uv = wants.moved.map(|[a, b, by]| a * u + b * v + by);
        beyond |= c.uv.iter().any(|v| !(-0.001..=1.001).contains(v));
    });
    let wide = match attributes.index("COLOR_0")? {
        Some(index) => source.shape(index)?.1,
        None => 4,
    };
    let paint = read("COLOR_0", wide)?;
    if wide == 3 {
        each(&mut corners, paint.as_deref(), |c, [r, g, b]: [f32; 3]| {
            c.paint = [r, g, b, 1.0];
        });
    } else {
        each(&mut corners, paint.as_deref(), |c, p: [f32; 4]| c.paint = p);
    }
    let see_through = corners.iter().any(|c| c.paint[3] < 0.999);
    let tangents = read("TANGENT", 4)?.filter(|_| has_normals);
    each(&mut corners, tangents.as_deref(), |c, t: [f32; 4]| {
        c.tangent = t;
    });
    let joints = read("JOINTS_0", 4)?.filter(|_| skinned);
    let weights = read("WEIGHTS_0", 4)?.filter(|_| skinned);
    let skinned = joints.is_some() && weights.is_some();
    each(&mut corners, joints.as_deref(), |c, j: [f32; 4]| {
        c.joints = j
    });
    each(&mut corners, weights.as_deref(), |c, w: [f32; 4]| {
        let w = w.map(|w| w.max(0.0));
        let sum: f32 = w.iter().sum();
        // Without any weight it follows the first bone.
        c.weights = if sum > 0.0 {
            w.map(|w| w / sum)
        } else {
            [1.0, 0.0, 0.0, 0.0]
        };
    });

    let mut indices = match part.index("indices")? {
        Some(index) => source.indices(index)?,
        None => (0..count as u32).collect(),
    };
    if let Some(index) = indices.iter().find(|&&i| i as usize >= count) {
        return Err(broken(format!("corner {index} of {count} is used")));
    }
    indices = triangles(source, indices, mode)?;
    // Which corner of the file each one comes from.
    let mut from: Vec<u32> = (0..count as u32).collect();
    if !has_normals {
        source.charge(indices.len() as u64 * size_of::<Corner>() as u64)?;
        flat(&mut corners, &mut indices, &mut from);
    }
    if wants.tangents && tangents.is_none() {
        source.charge(corners.len() as u64 * size_of::<Corner>() as u64)?;
        find_tangents(&mut corners, &mut indices, &mut from);
    }

    let stride = match (skinned, wants.rich) {
        (true, _) => SKINNED,
        (false, true) => RICH,
        (false, false) => STRIDE,
    };
    source.charge(corners.len() as u64 * stride as u64 * 4)?;
    let mut numbers = Vec::with_capacity(corners.len() * stride);
    let mut bones = vec![Around::NOTHING; if skinned { most_bones(&corners)? } else { 0 }];
    for c in &corners {
        numbers.extend(c.at.array());
        numbers.extend(c.normal.array());
        numbers.extend(c.uv);
        if stride >= RICH {
            numbers.extend(c.tangent);
            numbers.extend(c.paint);
        }
        if stride == SKINNED {
            numbers.extend(c.joints);
            numbers.extend(c.weights);
            for (&joint, _) in c.joints.iter().zip(&c.weights).filter(|(_, w)| **w > 0.0) {
                bones[joint as usize].add(c.at);
            }
        }
    }
    let bones = bones.into_iter().enumerate();
    let bones = bones.filter(|(_, around)| !around.is_empty());
    let bones = bones
        .map(|(joint, around)| (joint as u32, around))
        .collect();
    let mesh = Mesh::from_numbers(stride, numbers, indices).map_err(|e| broken(e.to_string()))?;
    let keys = keys(source, part, count, &from, has_normals)?;
    Ok(Some(Built {
        keys: (!keys.is_empty()).then(|| {
            Arc::new(Keys {
                rest: mesh.clone(),
                keys,
            })
        }),
        mesh,
        bones,
        see_through,
        beyond,
    }))
}

/// One more than the last bone that is named.
fn most_bones(corners: &[Corner]) -> Result<usize> {
    let last = corners.iter().flat_map(|c| c.joints).fold(0.0, f32::max);
    if last > 65535.0 {
        return Err(broken("a corner names a bone that cannot be"));
    }
    Ok(last as usize + 1)
}

/// Hands each corner its `N` numbers, if there are any.
fn each<const N: usize>(
    corners: &mut [Corner],
    numbers: Option<&[f32]>,
    mut set: impl FnMut(&mut Corner, [f32; N]),
) {
    if let Some(numbers) = numbers {
        for (corner, numbers) in corners.iter_mut().zip(numbers.as_chunks::<N>().0) {
            set(corner, *numbers);
        }
    }
}

/// Strips and fans as single triangles. What is left over at the end goes.
fn triangles(source: &Source, mut indices: Vec<u32>, mode: usize) -> Result<Vec<u32>> {
    if mode == 4 {
        indices.truncate(indices.len() / 3 * 3);
        return Ok(indices);
    }
    source.charge(indices.len() as u64 * 12)?;
    let windows = indices.windows(3).enumerate();
    Ok(windows
        .flat_map(|(i, w)| match mode {
            5 if i % 2 == 1 => [w[1], w[0], w[2]],
            5 => [w[0], w[1], w[2]],
            _ => [indices[0], w[1], w[2]],
        })
        .collect())
}

/// Gives every triangle corners of its own that face where it does.
fn flat(corners: &mut Vec<Corner>, indices: &mut Vec<u32>, from: &mut Vec<u32>) {
    let mut out: Vec<Corner> = indices.iter().map(|&i| corners[i as usize]).collect();
    for triangle in out.as_chunks_mut::<3>().0 {
        let [a, b, c] = triangle.map(|c| c.at);
        let normal = (b - a).cross(c - a).unit_or(Vec3::Y);
        triangle.iter_mut().for_each(|c| c.normal = normal);
    }
    *corners = out;
    *from = std::mem::take(indices);
    indices.extend(0..corners.len() as u32);
}

/// Works out which way pictures run on the surface. Corners shared by triangles on which a
/// picture is mirrored and ones on which it is not are split.
fn find_tangents(corners: &mut Vec<Corner>, indices: &mut [u32], from: &mut Vec<u32>) {
    let count = corners.len();
    // For each corner: the sum of directions, the side it has, and its twin on the other side.
    let mut sums = vec![Vec3::ZERO; count];
    let mut sides = vec![0.0_f32; count];
    let mut twins = vec![u32::MAX; count];
    for triangle in indices.as_chunks_mut::<3>().0 {
        let [a, b, c] = triangle.map(|i| corners[i as usize]);
        let (e, f) = (b.at - a.at, c.at - a.at);
        let [du, dv] = [0, 1].map(|i| b.uv[i] - a.uv[i]);
        let [eu, ev] = [0, 1].map(|i| c.uv[i] - a.uv[i]);
        let turn = du * ev - eu * dv;
        if turn == 0.0 || !turn.is_finite() {
            continue;
        }
        let right = ((e * ev - f * dv) * turn.signum()).unit_or(Vec3::ZERO);
        let down = (f * du - e * eu) * turn.signum();
        let side = if e.cross(f).cross(right).dot(down) > 0.0 {
            -1.0
        } else {
            1.0
        };
        for index in triangle {
            let mut at = *index as usize;
            if sides[at] == -side {
                if twins[at] == u32::MAX {
                    twins[at] = corners.len() as u32;
                    corners.push(corners[at]);
                    from.push(from[at]);
                    sums.push(Vec3::ZERO);
                    sides.push(side);
                    twins.push(*index);
                }
                at = twins[at] as usize;
                *index = at as u32;
            }
            sides[at] = side;
            sums[at] = sums[at] + right;
        }
    }
    for ((corner, sum), side) in corners.iter_mut().zip(sums).zip(sides) {
        let normal = corner.normal.unit_or(Vec3::Y);
        let other = Vec3::new(1.0, 0.0, 0.0);
        let other = if normal.x.abs() > 0.9 { Vec3::Y } else { other };
        let along = (sum - normal * normal.dot(sum)).unit_or(other.cross(normal).unit_or(other));
        let side = if side == 0.0 { 1.0 } else { side };
        corner.tangent = [along.x, along.y, along.z, side];
    }
}

/// The shape keys of a part, for corners that come `from` those of the file.
fn keys(
    source: &Source,
    part: &Value,
    count: usize,
    from: &[u32],
    normals: bool,
) -> Result<Vec<Key>> {
    let mut out = Vec::new();
    for target in part.list("targets") {
        let read = |name: &str| -> Result<Option<Vec<f32>>> {
            let Some(index) = target.index(name)? else {
                return Ok(None);
            };
            let numbers = source.floats(index, 3)?;
            if numbers.len() / 3 != count {
                return Err(broken("a shape key does not fit its mesh"));
            }
            Ok(Some(numbers))
        };
        let places = read("POSITION")?;
        let turns = if normals { read("NORMAL")? } else { None };
        source.charge(from.len() as u64 * size_of::<(u32, Vec3, Vec3)>() as u64)?;
        let pick = |numbers: &Option<Vec<f32>>, i: u32| -> Vec3 {
            let all = numbers.as_deref().unwrap_or_default();
            all.as_chunks::<3>()
                .0
                .get(i as usize)
                .map_or(Vec3::ZERO, |&v| v.into())
        };
        let moves = from.iter().enumerate();
        let moves = moves
            .map(|(corner, &i)| (corner as u32, pick(&places, i), pick(&turns, i)))
            .filter(|(_, at, normal)| *at != Vec3::ZERO || *normal != Vec3::ZERO);
        out.push(Key {
            moves: moves.collect(),
        });
    }
    Ok(out)
}
