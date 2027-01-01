//! What surfaces are made of.

use mara_types::Color;
use mara_ui::Image;

/// How the surface of a node looks. A plain [`Color`] is one too.
///
/// ```
/// use mara_3d::Material;
/// use mara_ui::Color;
///
/// let plastic = Material::new(Color::hex(0xe11d48)).rough(0.35);
/// let gold = Material::new(Color::hex(0xffd37a)).metal(1.0).rough(0.25);
/// let glass = Material::new(Color::hex(0x93c5fd).with_alpha(0.3)).rough(0.05);
/// # let _ = (plastic, gold, glass);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub(crate) color: Color,
    pub(crate) picture: Option<Image>,
    pub(crate) metal: f32,
    pub(crate) rough: f32,
    pub(crate) glow: Color,
    pub(crate) glow_strength: f32,
    pub(crate) two_sided: bool,
    pub(crate) unlit: bool,
    #[cfg(feature = "gltf")]
    pub(crate) look: Look,
}

/// What only surfaces of model files have. Meshes made for it have the numbers it needs.
#[cfg(feature = "gltf")]
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    /// The pictures at bindings 2 and 3, see `shaders/rich.wgsl`.
    pub relief: Option<Image>,
    pub lamps: Option<Image>,
    /// Shows nothing where it covers less than this, and is solid elsewhere.
    pub cut: Option<f32>,
    /// Takes the colors of the vertices.
    pub painted: bool,
    /// Lets through what is behind because of these colors.
    pub glass: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self::new(Color::WHITE)
    }
}

impl From<Color> for Material {
    fn from(color: Color) -> Self {
        Self::new(color)
    }
}

impl Material {
    /// Something of this color, neither shiny nor quite dull. A see-through color lets show
    /// what is behind.
    pub fn new(color: Color) -> Self {
        Self {
            color,
            picture: None,
            metal: 0.0,
            rough: 0.6,
            glow: Color::BLACK,
            glow_strength: 0.0,
            two_sided: false,
            unlit: false,
            #[cfg(feature = "gltf")]
            look: Look::default(),
        }
    }

    /// Lays a picture on the surface, multiplied with the color.
    pub fn picture(mut self, picture: Image) -> Self {
        self.picture = Some(picture);
        self
    }

    /// 1 for bare metal, which mirrors light in its own color; 0 for everything else.
    pub fn metal(mut self, metal: f32) -> Self {
        self.metal = metal;
        self
    }

    /// 0 for polished, 1 for chalk.
    pub fn rough(mut self, rough: f32) -> Self {
        self.rough = rough;
        self
    }

    /// Light the surface gives off by itself. It does not light other things.
    pub fn glow(mut self, color: Color, strength: f32) -> Self {
        (self.glow, self.glow_strength) = (color, strength);
        self
    }

    /// Shows triangles from behind too, for leaves, paper and open shapes.
    pub fn two_sided(mut self) -> Self {
        self.two_sided = true;
        self
    }

    /// Exactly its color, whatever shines on it.
    pub fn unlit(mut self) -> Self {
        self.unlit = true;
        self
    }

    pub(crate) fn see_through(&self) -> bool {
        #[cfg(feature = "gltf")]
        if self.look.cut.is_some() || self.look.glass {
            return self.look.cut.is_none();
        }
        self.color.a < 1.0 || self.picture.as_ref().is_some_and(|p| !p.opaque)
    }

    /// The last three blocks of an instance, see `scene.wgsl`.
    pub(crate) fn numbers(&self) -> [f32; 12] {
        let [r, g, b] = light_of(self.color);
        let glow = light_of(self.glow).map(|v| v * self.glow_strength.max(0.0));
        let unit = |v: f32| v.clamp(0.0, 1.0);
        let flags = u8::from(self.unlit) + 2 * u8::from(self.two_sided);
        #[cfg(feature = "gltf")]
        let (flags, cut) = (
            flags
                + 4 * u8::from(self.look.relief.is_some())
                + 8 * u8::from(self.look.lamps.is_some())
                + 16 * u8::from(self.look.painted)
                + 32 * u8::from(!self.see_through()),
            self.look.cut.unwrap_or(0.0),
        );
        #[cfg(not(feature = "gltf"))]
        let cut = 0.0;
        [
            r,
            g,
            b,
            unit(self.color.a),
            unit(self.metal),
            unit(self.rough),
            f32::from(flags),
            cut,
            glow[0],
            glow[1],
            glow[2],
            0.0,
        ]
    }
}

/// An sRGB color as amounts of light.
pub(crate) fn light_of(color: Color) -> [f32; 3] {
    [color.r, color.g, color.b].map(|v| {
        if v <= 0.04045 {
            v.max(0.0) / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}
