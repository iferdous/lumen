use crate::integrator::Technique;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_arch = "wasm32"), derive(clap::ValueEnum))]
pub enum View {
    Beauty,
    DirectOnly,
    Normals,
    PrimitiveId,
}

impl View {
    pub(crate) fn traces_lighting(self) -> bool {
        matches!(self, Self::Beauty | Self::DirectOnly)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RenderSettings {
    pub width: u32,
    pub height: u32,
    pub spp: u32,
    pub seed: u32,
    pub bounce_cap: u32,
    pub technique: Technique,
    pub view: View,
    pub count_rays: bool,
}

impl RenderSettings {
    pub fn aspect(self) -> f32 {
        self.width as f32 / self.height as f32
    }

    pub(crate) fn pixels(self) -> Result<usize, &'static str> {
        if self.width == 0 || self.height == 0 || self.spp == 0 {
            return Err("width, height and spp must all be positive");
        }
        let count = self
            .width
            .checked_mul(self.height)
            .ok_or("too many pixels for 32-bit sample IDs")?;
        Ok(count as usize)
    }
}
