use crate::gml::{self, runtime::Instruction, Compiler};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// A script, compiled the first time it is called.
///
/// The compiled tree takes roughly ten times the size of its source, and this game has 14 MB of
/// source: compiling everything up front needs about 150 MB. The source is kept LZ4-compressed and
/// [`ScriptCache`] drops the trees that have not been used for a while.
#[derive(Clone, Serialize, Deserialize)]
pub struct Script {
    pub name: gml::String,
    packed: Box<[u8]>,
    source_len: usize,
    #[serde(skip)]
    compiled: RefCell<Option<Rc<[Instruction]>>>,
    #[serde(skip)]
    last_used: Cell<u64>,
}

impl Script {
    pub fn new(name: gml::String, source: &[u8]) -> Self {
        let mut packed = Vec::new();
        lzzzz::lz4::compress_to_vec(source, &mut packed, lzzzz::lz4::ACC_LEVEL_DEFAULT)
            .expect("compressing a script into a Vec cannot fail");
        Self {
            name,
            packed: packed.into_boxed_slice(),
            source_len: source.len(),
            compiled: RefCell::new(None),
            last_used: Cell::new(0),
        }
    }

    pub fn source(&self) -> Vec<u8> {
        let mut out = vec![0; self.source_len];
        if self.source_len != 0 {
            lzzzz::lz4::decompress(&self.packed, &mut out).expect("script source was packed by us");
        }
        out
    }
}

/// Decides which compiled scripts stay in memory. Sizes are counted in bytes of source.
pub struct ScriptCache {
    budget: usize,
    used: usize,
    clock: u64,
}

impl Default for ScriptCache {
    fn default() -> Self {
        let budget = std::env::var("OPENGMK_SCRIPT_CACHE_KB")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .map(|kb| kb * 1024)
            .unwrap_or(if cfg!(all(target_os = "linux", target_arch = "arm")) { 1536 * 1024 } else { usize::MAX });
        Self { budget, used: 0, clock: 0 }
    }
}

impl ScriptCache {
    /// The compiled code of `scripts[id]`, or `None` if there is no such script.
    pub fn get(
        &mut self,
        scripts: &[Option<Box<Script>>],
        id: usize,
        compiler: &mut Compiler,
    ) -> gml::Result<Option<Rc<[Instruction]>>> {
        let Some(Some(script)) = scripts.get(id) else { return Ok(None) };
        self.clock += 1;
        script.last_used.set(self.clock);
        if let Some(code) = &*script.compiled.borrow() {
            return Ok(Some(code.clone()))
        }
        // Make room first, so the old trees and the new one are never in memory together.
        if self.used.saturating_add(script.source_len) > self.budget {
            self.shrink(scripts, (self.budget / 4 * 3).saturating_sub(script.source_len));
        }
        let code = compiler
            .compile(&script.source())
            .map_err(|e| gml::Error::FunctionError(script.name.decode_utf8().into_owned(), e.to_string()))?;
        *script.compiled.borrow_mut() = Some(code.clone());
        self.used += script.source_len;
        Ok(Some(code))
    }

    fn shrink(&mut self, scripts: &[Option<Box<Script>>], target: usize) {
        let mut loaded: Vec<_> = scripts.iter().flatten().filter(|s| s.compiled.borrow().is_some()).collect();
        loaded.sort_unstable_by_key(|s| s.last_used.get());
        self.used = loaded.iter().map(|s| s.source_len).sum();
        for script in loaded {
            if self.used <= target {
                break
            }
            // A script that is running right now holds its own reference, so this is safe.
            *script.compiled.borrow_mut() = None;
            self.used -= script.source_len;
        }
    }
}
