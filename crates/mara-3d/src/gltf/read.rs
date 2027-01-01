//! From the JSON of a file to nodes, surfaces, cameras and lights.

use super::buffers::Source;
use super::clip;
use super::data::{Data, FileNode, Shape, Skin};
use super::error::{Result, broken, too_large, unsupported};
use super::json::Value;
use super::pictures::{Maps, Pictures};
use super::shape::{Built, Wants, build};
use crate::camera::Camera;
use crate::light::Light;
use crate::material::Material;
use crate::math::{Around, Placed, Turn, Vec3};
use mara_types::Color;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;

/// Nodes, and shapes of all nodes together.
const MAX_NODES: usize = 1 << 16;
/// Levels of nodes in nodes.
const MAX_DEPTH: usize = 512;

/// Extensions a file may insist on.
const KNOWN: &[&str] = &[
    "KHR_texture_transform",
    "KHR_lights_punctual",
    "KHR_mesh_quantization",
    "EXT_texture_webp",
];

/// A surface, and what it needs of the meshes it lies on.
struct Surface {
    material: Material,
    wants: Wants,
    name: Option<Arc<str>>,
}

struct Reader<'a> {
    source: &'a Source,
    pictures: Pictures<'a>,
    notes: Vec<String>,
    surfaces: HashMap<Option<usize>, Arc<Surface>>,
    parts: HashMap<(usize, usize, bool), Option<Built>>,
}

pub(super) fn read(source: &Source) -> Result<Data> {
    for needed in source.json.list("extensionsRequired") {
        let Value::Text(name) = needed else {
            return Err(broken("it needs an extension without a name"));
        };
        // Materials that are more than Mara shows still look like something without it.
        if !KNOWN.contains(&&**name) && !name.starts_with("KHR_materials_") {
            return Err(unsupported(match &**name {
                "KHR_draco_mesh_compression" => {
                    "meshes compressed with Draco; export it without compression"
                }
                "KHR_texture_basisu" => "KTX pictures; export it with PNG or JPEG",
                other => other,
            }));
        }
    }
    let mut reader = Reader {
        source,
        pictures: Pictures::new(source),
        notes: Vec::new(),
        surfaces: HashMap::new(),
        parts: HashMap::new(),
    };
    reader.all()
}

impl Reader<'_> {
    fn note(&mut self, what: impl Into<String>) {
        let what = what.into();
        if !self.notes.contains(&what) {
            self.notes.push(what);
        }
    }

    fn all(&mut self) -> Result<Data> {
        let json = &self.source.json;
        let (order, numbers) = self.order()?;
        let mut nodes: Vec<FileNode> = Vec::with_capacity(order.len());
        let mut worlds: Vec<Placed> = Vec::with_capacity(order.len());
        for &(file, parent) in &order {
            let mut node = place(&json.list("nodes")[file])?;
            node.parent = parent;
            let own = node.local();
            worlds.push(parent.map_or(own, |p: usize| worlds[p].then(&own)));
            nodes.push(node);
        }

        let mut skins = Vec::new();
        for skin in json.list("skins") {
            skins.push(Arc::new(self.skin(skin, &numbers)?));
        }
        let (mut cameras, mut lights, mut shapes) = (Vec::new(), Vec::new(), 0);
        for (index, &(file, _)) in order.iter().enumerate() {
            let node = &json.list("nodes")[file];
            if let Some(mesh) = node.index("mesh")? {
                let skin = match node.index("skin")? {
                    Some(skin) => Some(
                        skins
                            .get(skin)
                            .ok_or_else(|| broken(format!("there is no skin {skin}")))?,
                    ),
                    None => None,
                };
                nodes[index].shapes = self.shapes(mesh, skin)?;
                shapes += nodes[index].shapes.len();
                if shapes > MAX_NODES {
                    return Err(too_large("it has over 65536 shapes"));
                }
                nodes[index].weights = self.weights(node, mesh)?;
                if nodes[index].name.is_none() {
                    let mesh = json.list("meshes").get(mesh);
                    nodes[index].name = mesh.and_then(|m| m.text("name")).map(Arc::from);
                }
            }
            if let Some(camera) = node.index("camera")? {
                let camera = json.list("cameras").get(camera);
                let camera = camera.ok_or_else(|| broken("a node has a camera that is missing"))?;
                let name = nodes[index].name.clone();
                let name = name.or_else(|| camera.text("name").map(Arc::from));
                cameras.push((name.unwrap_or_default(), seen_by(camera, &worlds[index])));
            }
            let light = |v: &Value| -> Option<Result<Option<usize>>> {
                let light = v.get("extensions")?.get("KHR_lights_punctual")?;
                Some(light.index("light"))
            };
            if let Some(light) = light(node).transpose()?.flatten() {
                lights.extend(self.light(light, &worlds[index])?);
            }
            if node
                .get("extensions")
                .is_some_and(|e| e.get("EXT_mesh_gpu_instancing").is_some())
            {
                self.note("copies made by EXT_mesh_gpu_instancing are shown once");
            }
        }

        let mut around = Around::NOTHING;
        for (node, world) in nodes.iter().zip(&worlds) {
            for shape in &node.shapes {
                match &shape.skin {
                    Some(skin) => {
                        for (bone, part) in shape.bones.iter() {
                            let (joint, back) = skin.bones[*bone as usize];
                            around.join(&part.placed(&worlds[joint].then(&back)));
                        }
                    }
                    None => around.join(&shape.mesh.around.placed(world)),
                }
            }
        }
        Ok(Data {
            clips: clip::read(self.source, &numbers, &nodes)?,
            nodes,
            cameras,
            lights,
            around,
            notes: std::mem::take(&mut self.notes),
        })
    }

    /// The nodes of the scene, outer ones before what is in them, each with the place of the one
    /// around it in this order. And where each node of the file is in it.
    #[allow(clippy::type_complexity)]
    fn order(&self) -> Result<(Vec<(usize, Option<usize>)>, Vec<Option<usize>>)> {
        let json = &self.source.json;
        let all = json.list("nodes");
        if all.len() > MAX_NODES {
            return Err(too_large("it has over 65536 nodes"));
        }
        let whole = |v: &Value| {
            v.whole()
                .filter(|&n| n < all.len())
                .ok_or_else(|| broken("a node is named that is not there"))
        };
        let scene = json.index("scene")?.unwrap_or(0);
        let mut roots: Vec<usize> = Vec::new();
        match json.list("scenes").get(scene) {
            Some(scene) => {
                for root in scene.list("nodes") {
                    roots.push(whole(root)?);
                }
            }
            None => {
                let mut inner = vec![false; all.len()];
                for child in all.iter().flat_map(|n| n.list("children")) {
                    inner[whole(child)?] = true;
                }
                roots.extend((0..all.len()).filter(|&i| !inner[i]));
            }
        }
        let mut order = Vec::with_capacity(all.len());
        let mut numbers = vec![None; all.len()];
        let mut todo: Vec<(usize, Option<usize>, usize)> =
            roots.into_iter().rev().map(|n| (n, None, 0)).collect();
        while let Some((node, parent, depth)) = todo.pop() {
            if numbers[node].replace(order.len()).is_some() {
                return Err(broken(format!("node {node} is in two places")));
            }
            if depth > MAX_DEPTH {
                return Err(too_large("its nodes lie over 512 deep in each other"));
            }
            let index = order.len();
            order.push((node, parent));
            for child in all[node].list("children").iter().rev() {
                todo.push((whole(child)?, Some(index), depth + 1));
            }
            // A node named many times is found out above, but only when its turn comes.
            if todo.len() > MAX_NODES * 2 {
                return Err(broken("nodes are in two places"));
            }
        }
        Ok((order, numbers))
    }

    fn skin(&self, skin: &Value, numbers: &[Option<usize>]) -> Result<Skin> {
        let joints = skin.list("joints");
        if joints.is_empty() || joints.len() > MAX_NODES {
            return Err(broken("a skin has no bones or too many"));
        }
        let backs = match skin.index("inverseBindMatrices")? {
            Some(index) => self.source.floats(index, 16)?,
            None => Vec::new(),
        };
        if !backs.is_empty() && backs.len() / 16 < joints.len() {
            return Err(broken("a skin has more bones than places for them"));
        }
        let mut backs = backs.as_chunks::<16>().0.iter();
        let bones = joints.iter().map(|joint| {
            let node = joint.whole().and_then(|n| *numbers.get(n)?);
            let node = node.ok_or_else(|| broken("a bone is no node of the scene"))?;
            Ok((node, backs.next().map_or(Placed::HERE, placed)))
        });
        Ok(Skin {
            bones: bones.collect::<Result<_>>()?,
        })
    }

    fn weights(&self, node: &Value, mesh: usize) -> Result<Arc<[f32]>> {
        let mesh = self.source.json.list("meshes").get(mesh);
        let own = node.list("weights");
        let weights = match mesh {
            Some(mesh) if own.is_empty() => mesh.list("weights"),
            _ => own,
        };
        if weights.len() > 1024 {
            return Err(too_large("a mesh has over 1024 shape keys"));
        }
        let number = |w: &Value| w.number().ok_or_else(|| broken("a weight is no number"));
        weights.iter().map(number).collect()
    }

    fn shapes(&mut self, mesh: usize, skin: Option<&Arc<Skin>>) -> Result<Vec<Shape>> {
        let json = &self.source.json;
        let meshes = json.list("meshes");
        let parts = meshes
            .get(mesh)
            .ok_or_else(|| broken(format!("there is no mesh {mesh}")))?
            .list("primitives");
        if parts.len() > MAX_NODES {
            return Err(too_large("a mesh has over 65536 parts"));
        }
        let mut out = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let attributes = part.get("attributes");
            let has = |name| attributes.is_some_and(|a| a.get(name).is_some());
            let skinned = skin.is_some() && has("JOINTS_0") && has("WEIGHTS_0");
            let surface = self.surface(part.index("material")?)?;
            let painted = has("COLOR_0");
            let key = (mesh, index, skinned);
            if !self.parts.contains_key(&key) {
                let wants = Wants {
                    rich: surface.wants.rich || painted,
                    ..surface.wants
                };
                let built = build(self.source, part, wants, skinned)?;
                if built.is_none() {
                    self.note("points and lines are left out");
                }
                if has("JOINTS_1") {
                    self.note("corners follow at most four bones");
                }
                self.parts.insert(key, built);
            }
            let Some(Some(built)) = self.parts.get(&key).cloned() else {
                continue;
            };
            if built.beyond && self.ends(part)? {
                self.note("pictures go on at their edges by repeating");
            }
            if let (Some(skin), Some((last, _))) = (skin, built.bones.last())
                && *last as usize >= skin.bones.len()
            {
                return Err(broken("a mesh names a bone its skin does not have"));
            }
            let mut material = surface.material.clone();
            material.look.painted = painted;
            material.look.glass &= built.see_through;
            out.push(Shape {
                mesh: built.mesh,
                material,
                surface: surface.name.clone(),
                skin: skin.filter(|_| skinned).cloned(),
                bones: built.bones,
                keys: built.keys,
            });
        }
        Ok(out)
    }

    /// Whether a picture of the part is meant to end or to be mirrored at its edges.
    fn ends(&self, part: &Value) -> Result<bool> {
        let json = &self.source.json;
        let material = part.index("material")?;
        let material = material.and_then(|m| json.list("materials").get(m));
        let base = material
            .and_then(|m| m.get("pbrMetallicRoughness"))
            .and_then(|p| p.get("baseColorTexture"));
        let Some(texture) = base.map(|b| b.index("index")).transpose()?.flatten() else {
            return Ok(false);
        };
        let texture = json.list("textures").get(texture);
        let sampler = texture.map(|t| t.index("sampler")).transpose()?.flatten();
        let sampler = sampler.and_then(|s| json.list("samplers").get(s));
        let other = |name| sampler.is_some_and(|s| s.number_or(name, 10497.0) != 10497.0);
        Ok(other("wrapS") || other("wrapT"))
    }

    fn surface(&mut self, index: Option<usize>) -> Result<Arc<Surface>> {
        if let Some(known) = self.surfaces.get(&index) {
            return Ok(Arc::clone(known));
        }
        let materials = self.source.json.list("materials");
        let empty = Value::Null;
        let json = match index {
            Some(index) => materials
                .get(index)
                .ok_or_else(|| broken(format!("there is no material {index}")))?,
            None => &empty,
        };
        let surface = Arc::new(self.make_surface(json)?);
        self.surfaces.insert(index, Arc::clone(&surface));
        Ok(surface)
    }

    fn make_surface(&mut self, json: &Value) -> Result<Surface> {
        let extension = |name: &str| json.get("extensions").and_then(|e| e.get(name));
        let body = json.get("pbrMetallicRoughness").unwrap_or(&Value::Null);
        let [r, g, b, a] = body.numbers("baseColorFactor", [1.0; 4])?;
        let mode = json.text("alphaMode").unwrap_or("OPAQUE");
        let alpha = if mode == "OPAQUE" { 1.0 } else { a };
        let mut material = Material::new(shown([r, g, b], alpha))
            .metal(body.number_or("metallicFactor", 1.0))
            .rough(body.number_or("roughnessFactor", 1.0));
        material.two_sided = json.flag("doubleSided");
        material.unlit = extension("KHR_materials_unlit").is_some();
        material.look.glass = mode == "BLEND";
        if mode == "MASK" {
            material.look.cut = Some(json.number_or("alphaCutoff", 0.5));
        }
        let glow = json.numbers("emissiveFactor", [0.0; 3])?;
        let strength = extension("KHR_materials_emissive_strength")
            .map_or(1.0, |e| e.number_or("emissiveStrength", 1.0));
        material = material.glow(shown(glow, 1.0), strength);

        // All pictures of a material have to lie on the mesh the same way.
        let mut lies: Option<(usize, [[f32; 3]; 2])> = None;
        let mut other = false;
        let mut picture = |of: &Value, name: &str| -> Result<Option<(usize, Value)>> {
            let Some(texture) = of.get(name) else {
                return Ok(None);
            };
            let index = texture.index("index")?;
            let index = index.ok_or_else(|| broken("a material names no texture"))?;
            let way = way(texture)?;
            if *lies.get_or_insert(way) != way {
                other = true;
                return Ok(None);
            }
            Ok(Some((self.pictures.of_texture(index)?, texture.clone())))
        };
        let color = picture(body, "baseColorTexture")?;
        let normal = picture(json, "normalTexture")?;
        let surface = picture(body, "metallicRoughnessTexture")?;
        let glow = picture(json, "emissiveTexture")?;
        let occlusion = picture(json, "occlusionTexture")?;
        if let Some((index, _)) = color {
            material.picture = Some(self.pictures.color(index, mode == "OPAQUE")?);
        }
        let maps = if material.unlit {
            Maps {
                glow: glow.map(|g| g.0),
                ..Maps::default()
            }
        } else {
            Maps {
                normal: normal.map(|(i, t)| (i, t.number_or("scale", 1.0))),
                surface: surface.map(|s| s.0),
                occlusion: occlusion.map(|(i, t)| (i, t.number_or("strength", 1.0))),
                glow: glow.map(|g| g.0),
            }
        };
        (material.look.relief, material.look.lamps) = self.pictures.others(maps)?;
        let (set, moved) = lies.unwrap_or((0, STAYS));
        let name = json.text("name").map(Arc::from);
        if other {
            self.note(format!(
                "`{}` leaves out pictures that lie differently from its color",
                name.as_deref().unwrap_or("a material")
            ));
        }
        for what in [
            "anisotropy",
            "clearcoat",
            "dispersion",
            "ior",
            "iridescence",
            "pbrSpecularGlossiness",
            "sheen",
            "specular",
            "transmission",
            "volume",
        ] {
            if extension(&format!("KHR_materials_{what}")).is_some() {
                self.note(format!("materials are shown without `{what}`"));
            }
        }
        let look = &material.look;
        Ok(Surface {
            wants: Wants {
                set,
                moved,
                tangents: maps.normal.is_some(),
                rich: look.relief.is_some() || look.lamps.is_some() || look.cut.is_some(),
            },
            material,
            name,
        })
    }

    /// A light of the file where `world` is.
    fn light(&mut self, index: usize, world: &Placed) -> Result<Option<Light>> {
        let all = self.source.json.get("extensions");
        let all = all.and_then(|e| e.get("KHR_lights_punctual"));
        let light = all.and_then(|e| e.list("lights").get(index));
        let light = light.ok_or_else(|| broken(format!("there is no light {index}")))?;
        let color = shown(light.numbers("color", [1.0; 3])?, 1.0);
        // Strength 1 stands for PI times as much light, so that white shines white.
        let strength = light.number_or("intensity", 1.0).max(0.0) / PI;
        Ok(match light.text("type") {
            Some("directional") => {
                let along = -world.z;
                Some(Light::sun(along).color(color).strength(strength))
            }
            Some("point") => {
                // Without a range it goes on forever: until a hundredth of full light is left.
                let reach = light.number_or("range", (strength * 100.0).sqrt().max(0.01));
                let light = Light::point(world.at).color(color).strength(strength);
                Some(light.reach(reach))
            }
            _ => {
                self.note("spot lights are left out");
                None
            }
        })
    }
}

const STAYS: [[f32; 3]; 2] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// Which picture coordinates a texture uses and how it moves them.
fn way(texture: &Value) -> Result<(usize, [[f32; 3]; 2])> {
    let set = texture.index("texCoord")?.unwrap_or(0);
    let moved = texture.get("extensions");
    let Some(moved) = moved.and_then(|e| e.get("KHR_texture_transform")) else {
        return Ok((set, STAYS));
    };
    let set = moved.index("texCoord")?.unwrap_or(set);
    let [x, y] = moved.numbers("offset", [0.0; 2])?;
    let [w, h] = moved.numbers("scale", [1.0; 2])?;
    let (sin, cos) = moved.number_or("rotation", 0.0).sin_cos();
    Ok((set, [[cos * w, sin * h, x], [-sin * w, cos * h, y]]))
}

/// Amounts of light as a color, which may be brighter than white.
fn shown(light: [f32; 3], alpha: f32) -> Color {
    let [r, g, b] = light.map(|v| {
        if v <= 0.003_130_8 {
            v.max(0.0) * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    });
    Color::new(r, g, b, alpha.clamp(0.0, 1.0))
}

/// The first three rows of a matrix stored by columns.
fn placed(m: &[f32; 16]) -> Placed {
    let column = |i: usize| Vec3::new(m[i * 4], m[i * 4 + 1], m[i * 4 + 2]);
    Placed {
        x: column(0),
        y: column(1),
        z: column(2),
        at: column(3),
    }
}

fn place(node: &Value) -> Result<FileNode> {
    let fixed = match node.get("matrix") {
        Some(_) => Some(placed(&node.numbers("matrix", [0.0; 16])?)),
        None => None,
    };
    let at = node.numbers("translation", [0.0; 3])?;
    let turn = node.numbers("rotation", [0.0, 0.0, 0.0, 1.0])?;
    let size = node.numbers("scale", [1.0; 3])?;
    Ok(FileNode {
        name: node.text("name").map(Arc::from),
        parent: None,
        at: at.into(),
        turn: Turn::from_numbers(turn),
        size: size.into(),
        fixed,
        shapes: Vec::new(),
        weights: Arc::from([]),
    })
}

/// A camera of the file that stands where `world` is.
fn seen_by(camera: &Value, world: &Placed) -> Camera {
    let ahead = (-world.z).unit_or(Vec3::new(0.0, 0.0, -1.0));
    let made = Camera::new(world.at, world.at + ahead).up(world.y.unit_or(Vec3::Y));
    let lens = |name| camera.get(name).unwrap_or(&Value::Null);
    let (made, lens) = if camera.text("type") == Some("orthographic") {
        let lens = lens("orthographic");
        (made.flat(lens.number_or("ymag", 1.0) * 2.0), lens)
    } else {
        let lens = lens("perspective");
        let angle = lens.number_or("yfov", 0.7).to_degrees();
        (made.angle(angle), lens)
    };
    let near = lens.number_or("znear", 0.1).max(0.0);
    made.range(near, lens.number_or("zfar", near.max(0.1) * 10000.0))
}
