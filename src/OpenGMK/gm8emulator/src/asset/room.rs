use crate::{
    game::{Background, View},
    gml::{self, runtime::Instruction},
    tile::Tile,
    types::{Colour, ID},
};
use serde::{Deserialize, Serialize};
use std::rc::Rc;

#[derive(Clone, Serialize, Deserialize)]
pub struct Room {
    pub name: gml::String,
    pub caption: gml::String,
    pub width: u32,
    pub height: u32,
    pub speed: u32,
    pub persistent: bool,
    pub bg_colour: Colour,
    pub clear_screen: bool,
    pub creation_code: Result<Rc<[Instruction]>, String>,

    pub backgrounds: Vec<Background>,
    pub views_enabled: bool,
    pub views: Vec<View>,
    pub instances: Vec<Instance>,
    pub tiles: Vec<Tile>,
    /// Set while `instances` and `tiles` leave out what is still in the pack file.
    #[serde(skip)]
    pub paged: Option<crate::pack::Token>,
}

impl Room {
    /// Brings in the instances and tiles that were left in the pack, ahead of any added since.
    pub fn load_contents(&mut self, compiler: &mut gml::Compiler) -> Result<(), String> {
        let Some(token) = self.paged.take() else { return Ok(()) };
        let full = token.load_room().map_err(|e| format!("could not read room {}: {}", self.name, e))?;
        let added = std::mem::take(&mut self.instances);
        self.instances = full.instances.iter().map(|i| Instance::new(i, compiler)).chain(added).collect();
        self.tiles = full.tiles.iter().map(Tile::new).collect();
        Ok(())
    }
}

/// An instance stored in a Room
#[derive(Clone, Serialize, Deserialize)]
pub struct Instance {
    pub x: i32,
    pub y: i32,
    pub object: i32,
    pub id: ID,
    pub creation: Result<Rc<[Instruction]>, String>,
    pub xscale: f64,
    pub yscale: f64,
    pub blend: u32,
    pub angle: f64,
}

impl Instance {
    pub fn new(i: &gm8exe::asset::room::Instance, compiler: &mut gml::Compiler) -> Self {
        Self {
            x: i.x,
            y: i.y,
            object: i.object,
            id: i.id,
            creation: compiler
                .compile(&i.creation_code.0)
                .map_err(|e| format!("Compiler error in creation code of instance {}: {}", i.id, e)),
            xscale: i.xscale,
            yscale: i.yscale,
            blend: i.blend,
            angle: i.angle,
        }
    }
}
