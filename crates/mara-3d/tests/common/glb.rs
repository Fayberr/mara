//! Small model files made by code.
#![allow(dead_code)]

/// Collects numbers and pictures, and writes them as a `.glb`.
#[derive(Default)]
pub struct Glb {
    data: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
    images: Vec<String>,
}

impl Glb {
    fn view(&mut self, bytes: &[u8]) -> usize {
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        self.views.push(format!(
            r#"{{"buffer": 0, "byteOffset": {}, "byteLength": {}}}"#,
            self.data.len(),
            bytes.len()
        ));
        self.data.extend(bytes);
        self.views.len() - 1
    }

    fn accessor(&mut self, view: usize, kind: u32, count: usize, wide: usize) -> usize {
        let wide = ["", "SCALAR", "VEC2", "VEC3", "VEC4"]
            .get(wide)
            .unwrap_or(&"MAT4");
        self.accessors.push(format!(
            r#"{{"bufferView": {view}, "componentType": {kind}, "count": {count}, "type": "{wide}"}}"#
        ));
        self.accessors.len() - 1
    }

    /// Returns the number of the accessor.
    pub fn floats(&mut self, wide: usize, numbers: &[f32]) -> usize {
        let bytes: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.accessor(view, 5126, numbers.len() / wide, wide)
    }

    pub fn shorts(&mut self, wide: usize, numbers: &[u16]) -> usize {
        let bytes: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.accessor(view, 5123, numbers.len() / wide, wide)
    }

    /// Adds a picture of `width` straight RGBA pixels a row. It has the texture of this number.
    pub fn picture(&mut self, width: u32, pixels: &[[u8; 4]]) -> usize {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, pixels.len() as u32 / width);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().expect("a header");
        writer
            .write_image_data(pixels.as_flattened())
            .expect("pixels");
        writer.finish().expect("an end");
        let view = self.view(&file);
        self.images.push(format!(
            r#"{{"bufferView": {view}, "mimeType": "image/png"}}"#
        ));
        self.images.len() - 1
    }

    /// The attributes and indices of an upright square from -1 to 1 that faces the viewer, with
    /// the picture once on it. `{` stays open for more attributes: end it with `square_end`.
    pub fn square(&mut self) -> String {
        let at = self.floats(
            3,
            &[
                -1.0, 1.0, 0.0, -1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0,
            ],
        );
        let normal = self.floats(3, &[0.0, 0.0, 1.0].repeat(4));
        let uv = self.floats(2, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0]);
        let indices = self.shorts(1, &[0, 1, 2, 0, 2, 3]);
        format!(
            r#""indices": {indices}, "attributes": {{"POSITION": {at}, "NORMAL": {normal}, "TEXCOORD_0": {uv}"#
        )
    }

    /// `rest` are more members of the JSON.
    pub fn finish(&self, rest: &str) -> Vec<u8> {
        let textures = (0..self.images.len()).map(|i| format!(r#"{{"source": {i}}}"#));
        let mut list = String::new();
        for (name, items) in [
            ("bufferViews", self.views.clone()),
            ("accessors", self.accessors.clone()),
            ("images", self.images.clone()),
            ("textures", textures.collect()),
        ] {
            if !items.is_empty() {
                list += &format!("\"{name}\": [{}], ", items.join(", "));
            }
        }
        let text = format!(
            r#"{{"asset": {{"version": "2.0"}}, "buffers": [{{"byteLength": {}}}], {list}{rest}}}"#,
            self.data.len()
        );
        glb(&text, &self.data)
    }
}

pub fn glb(text: &str, data: &[u8]) -> Vec<u8> {
    let mut text = text.as_bytes().to_vec();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut data = data.to_vec();
    data.resize(data.len().next_multiple_of(4), 0);
    let length = 12 + 8 + text.len() + 8 + data.len();
    let mut file = b"glTF".to_vec();
    file.extend(2_u32.to_le_bytes());
    file.extend((length as u32).to_le_bytes());
    for (kind, chunk) in [(b"JSON", text), (b"BIN\0", data)] {
        file.extend((chunk.len() as u32).to_le_bytes());
        file.extend(kind);
        file.extend(chunk);
    }
    file
}

/// Four different quarters.
pub const QUARTERS: [[u8; 4]; 4] = [
    [220, 60, 50, 255],
    [60, 160, 80, 255],
    [50, 90, 220, 255],
    [240, 200, 60, 255],
];

/// One square with a material: its JSON without the braces.
pub fn square(pictures: &[(u32, &[[u8; 4]])], material: &str) -> Vec<u8> {
    let mut file = Glb::default();
    let square = file.square();
    for (width, pixels) in pictures {
        file.picture(*width, pixels);
    }
    file.finish(&format!(
        r#""nodes": [{{"mesh": 0, "name": "Square"}}],
        "meshes": [{{"primitives": [{{{square}}}, "material": 0}}]}}],
        "materials": [{{"name": "Paint", {material}}}]"#
    ))
}

/// The corners and indices of a box from `low` to `high`, each side with its own corners.
fn block(low: [f32; 3], high: [f32; 3]) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u16>) {
    let (mut at, mut normals, mut uv, mut indices) = (vec![], vec![], vec![], vec![]);
    for side in 0..6 {
        let (axis, front) = (side / 2, side % 2 == 0);
        let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
        let first = (at.len() / 3) as u16;
        for (s, t) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            let mut p = [0.0; 3];
            p[axis] = if front { high[axis] } else { low[axis] };
            p[b] = if s == 1 { high[b] } else { low[b] };
            p[c] = if t == 1 { high[c] } else { low[c] };
            at.extend(p);
            let mut n = [0.0; 3];
            n[axis] = if front { 1.0 } else { -1.0 };
            normals.extend(n);
            uv.extend([s as f32, 1.0 - t as f32]);
        }
        let turn = if front {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        indices.extend(turn.map(|i| first + i));
    }
    (at, normals, uv, indices)
}

/// Boards of wood, 16 pixels wide and high.
fn boards() -> Vec<[u8; 4]> {
    (0..256)
        .map(|i| {
            let (x, y) = (i % 16, i / 16);
            let board = y / 4;
            let gap = y % 4 == 3 || (x + board * 7) % 16 == 15;
            // Each board has a tone of its own, and streaks along it.
            let tone = [0, 14, 6, 20][board as usize] + (x * 5 + y * 3) % 7;
            let tone = if gap { -60 } else { tone };
            [170 + tone, 116 + tone, 66 + tone, 255].map(|v| v.clamp(0, 255) as u8)
        })
        .collect()
}

/// A chest: a body of boards, and a lid on a hinge at its back edge. From -1 to 1 in x. Its clip
/// "Open" lifts the lid within a second.
pub fn chest() -> Vec<u8> {
    let mut file = Glb::default();
    let mut part = |low, high| {
        let (at, normals, uv, indices) = block(low, high);
        let (at, normals) = (file.floats(3, &at), file.floats(3, &normals));
        let (uv, indices) = (file.floats(2, &uv), file.shorts(1, &indices));
        format!(
            r#""indices": {indices}, "attributes": {{"POSITION": {at}, "NORMAL": {normals}, "TEXCOORD_0": {uv}}}"#
        )
    };
    let body = part([-1.0, 0.0, -0.6], [1.0, 1.0, 0.6]);
    // Counted from the hinge.
    let lid = part([-1.0, 0.0, 0.0], [1.0, 0.3, 1.2]);
    file.picture(16, &boards());
    let times = file.floats(1, &[0.0, 1.0]);
    // Around the axis to the right, 75 degrees backward.
    let (sin, cos) = (-75.0_f32.to_radians() * 0.5).sin_cos();
    let turns = file.floats(4, &[0.0, 0.0, 0.0, 1.0, sin, 0.0, 0.0, cos]);
    file.finish(&format!(
        r#""scenes": [{{"nodes": [0]}}],
        "animations": [{{"name": "Open", "samplers": [{{"input": {times}, "output": {turns}}}],
            "channels": [{{"sampler": 0, "target": {{"node": 2, "path": "rotation"}}}}]}}],
        "nodes": [
            {{"name": "Chest", "children": [1, 2, 3, 4]}},
            {{"name": "Body", "mesh": 0}},
            {{"name": "Lid", "mesh": 1, "translation": [0, 1, -0.6]}},
            {{"name": "Front", "camera": 0, "translation": [0, 0.5, 8]}},
            {{"name": "Lamp", "translation": [0, 3, 0], "extensions": {{"KHR_lights_punctual": {{"light": 0}}}}}}],
        "cameras": [{{"type": "orthographic", "orthographic": {{"ymag": 2, "xmag": 2, "znear": 1, "zfar": 20}}}}],
        "extensionsUsed": ["KHR_lights_punctual"],
        "extensions": {{"KHR_lights_punctual": {{"lights": [
            {{"type": "point", "intensity": 31.415926, "range": 9}}]}}}},
        "meshes": [{{"primitives": [{{{body}, "material": 0}}]}}, {{"primitives": [{{{lid}, "material": 1}}]}}],
        "materials": [
            {{"name": "Boards", "pbrMetallicRoughness": {{"baseColorTexture": {{"index": 0}}, "metallicFactor": 0}}}},
            {{"name": "Wood", "pbrMetallicRoughness": {{"baseColorFactor": [0.24, 0.1, 0.04, 1], "metallicFactor": 0, "roughnessFactor": 0.7}}}}]"#
    ))
}

/// An upright arm of two bones, 2 high and 0.4 wide, that bends at half its height. Its clips:
/// "Bend" turns the upper bone by a quarter to the left within a second, "Rise" moves the whole
/// by 1 upward within two, and "Blink" jumps.
pub fn arm() -> Vec<u8> {
    let mut file = Glb::default();
    let (mut at, mut normals, mut joints, mut weights, mut indices) =
        (vec![], vec![], vec![], vec![], vec![]);
    const ROWS: u16 = 16;
    const AROUND: u16 = 16;
    for row in 0..=ROWS {
        let y = f32::from(row) / f32::from(ROWS) * 2.0;
        // Blends from one bone to the other over the middle fifth.
        let upper = ((y - 1.0) / 0.4 + 0.5).clamp(0.0, 1.0);
        for part in 0..=AROUND {
            let (sin, cos) =
                (f32::from(part) / f32::from(AROUND) * std::f32::consts::TAU).sin_cos();
            at.extend([cos * 0.2, y, -sin * 0.2]);
            normals.extend([cos, 0.0, -sin]);
            joints.extend([0_u16, 1, 0, 0]);
            weights.extend([1.0 - upper, upper, 0.0, 0.0]);
            if row < ROWS && part < AROUND {
                let a = row * (AROUND + 1) + part;
                let (b, c, d) = (a + 1, a + AROUND + 1, a + AROUND + 2);
                indices.extend([a, b, d, a, d, c]);
            }
        }
    }
    let (at, normals) = (file.floats(3, &at), file.floats(3, &normals));
    let (joints, weights) = (file.shorts(4, &joints), file.floats(4, &weights));
    let indices = file.shorts(1, &indices);
    let mut backs = [0.0; 32];
    for bone in 0..2 {
        for i in 0..4 {
            backs[bone * 16 + i * 5] = 1.0;
        }
    }
    // The upper bone stands at height 1.
    backs[16 + 13] = -1.0;
    let backs = file.floats(16, &backs);
    let (second, two) = (file.floats(1, &[0.0, 1.0]), file.floats(1, &[0.0, 2.0]));
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let bend = file.floats(4, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, half, half]);
    let rise = file.floats(3, &[0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let blink = file.floats(3, &[1.0, 1.0, 1.0, 2.0, 1.0, 1.0]);
    file.finish(&format!(
        r#""scenes": [{{"nodes": [0]}}],
        "nodes": [
            {{"name": "Arm", "children": [1, 2]}},
            {{"name": "Skin", "mesh": 0, "skin": 0, "translation": [50, 0, 0]}},
            {{"name": "Lower", "children": [3]}},
            {{"name": "Upper", "translation": [0, 1, 0]}}],
        "skins": [{{"joints": [2, 3], "inverseBindMatrices": {backs}}}],
        "meshes": [{{"primitives": [{{"indices": {indices}, "material": 0, "attributes": {{
            "POSITION": {at}, "NORMAL": {normals}, "JOINTS_0": {joints}, "WEIGHTS_0": {weights}}}}}]}}],
        "materials": [{{"pbrMetallicRoughness": {{"baseColorFactor": [0.05, 0.25, 0.6, 1], "metallicFactor": 0, "roughnessFactor": 0.5}}}}],
        "animations": [
            {{"name": "Bend", "samplers": [{{"input": {second}, "output": {bend}}}],
              "channels": [{{"sampler": 0, "target": {{"node": 3, "path": "rotation"}}}}]}},
            {{"name": "Rise", "samplers": [{{"input": {two}, "output": {rise}}}],
              "channels": [{{"sampler": 0, "target": {{"node": 0, "path": "translation"}}}}]}},
            {{"name": "Blink", "samplers": [{{"input": {second}, "output": {blink}, "interpolation": "STEP"}}],
              "channels": [{{"sampler": 0, "target": {{"node": 0, "path": "scale"}}}}]}}]"#
    ))
}

/// A square with one shape key that moves it by 1 to the right, half of which shows at rest. Its
/// clip "Push" takes the key from nothing to all within a second.
pub fn pushed() -> Vec<u8> {
    let mut file = Glb::default();
    let square = file.square();
    let right = file.floats(3, &[1.0, 0.0, 0.0].repeat(4));
    let (times, shares) = (file.floats(1, &[0.0, 1.0]), file.floats(1, &[0.0, 1.0]));
    file.finish(&format!(
        r#""nodes": [{{"mesh": 0}}],
        "meshes": [{{"weights": [0.5], "primitives": [{{{square}}}, "targets": [{{"POSITION": {right}}}], "material": 0}}]}}],
        "materials": [{{"extensions": {{"KHR_materials_unlit": {{}}}}, "pbrMetallicRoughness": {{"baseColorFactor": [0, 0, 1, 1]}}}}],
        "animations": [{{"name": "Push", "samplers": [{{"input": {times}, "output": {shares}}}],
            "channels": [{{"sampler": 0, "target": {{"node": 0, "path": "weights"}}}}]}}]"#
    ))
}
