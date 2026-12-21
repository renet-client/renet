//! The services map objects reach through their back pointers.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use renet_engine::storage::Storage;
use renet_graphics::{Graphics, TextureHandle};
use renet_sound::Sound;

use crate::mapitems::layer::LayerRef;

/// `CEditor` as seen from map objects: `Graphics()`, `Sound()`, `Storage()`
/// and `Client()->GlobalTime()`. The graphics and sound are optional so the
/// map model can be used without a window (tests, tools).
pub struct EditorEnv {
    pub graphics: Option<Rc<RefCell<Graphics>>>,
    pub sound: Option<Rc<RefCell<Sound>>>,
    pub storage: Arc<Storage>,
    /// `Client()->GlobalTime()`, updated by the editor every frame.
    pub global_time: Cell<f32>,
    /// Textures of map objects dropped while the graphics were borrowed
    /// (unloaded at the end of the editor's frame).
    pub pending_texture_unloads: RefCell<Vec<TextureHandle>>,
}

impl EditorEnv {
    pub fn new(
        graphics: Option<Rc<RefCell<Graphics>>>,
        sound: Option<Rc<RefCell<Sound>>>,
        storage: Arc<Storage>,
    ) -> Rc<Self> {
        Rc::new(EditorEnv {
            graphics,
            sound,
            storage,
            global_time: Cell::new(0.0),
            pending_texture_unloads: RefCell::new(Vec::new()),
        })
    }

    /// `Graphics()->UnloadTexture`: now, or once the graphics are free.
    pub fn unload_texture(&self, texture: &mut TextureHandle) {
        if !texture.is_valid() {
            return;
        }
        match self.graphics() {
            Some(mut g) => g.unload_texture(texture),
            None if self.graphics.is_some() => {
                self.pending_texture_unloads.borrow_mut().push(*texture);
                *texture = TextureHandle::default();
            }
            None => {}
        }
    }

    /// `Graphics()`: the graphics, also while the editor's UI has them
    /// borrowed (see [`with_lent_graphics`]).
    pub fn graphics(&self) -> Option<GfxRef<'_>> {
        let g = self.graphics.as_ref()?;
        match g.try_borrow_mut() {
            Ok(g) => Some(GfxRef::Borrowed(g)),
            Err(_) => {
                let p = LENT_GRAPHICS.with(|l| l.get());
                if p.is_null() {
                    None
                } else {
                    // SAFETY: set by `with_lent_graphics` from the `&mut
                    // Graphics` borrowed out of this cell, for the duration
                    // of a call that does not use it meanwhile.
                    Some(GfxRef::Lent(unsafe { &mut *p }))
                }
            }
        }
    }

    /// Unloads the textures [`Self::unload_texture`] could not unload.
    pub fn process_pending_unloads(&self, graphics: &mut Graphics) {
        for mut t in self.pending_texture_unloads.borrow_mut().drain(..) {
            graphics.unload_texture(&mut t);
        }
    }

    pub fn global_time(&self) -> f32 {
        self.global_time.get()
    }
}

/// The part of `CEditorMap` its objects reach through `Map()`.
pub struct MapShared {
    pub env: Rc<EditorEnv>,
    /// `m_Modified`: unsaved changes for manual save.
    pub modified: Cell<bool>,
    /// `m_ModifiedAuto`: unsaved changes for autosave.
    pub modified_auto: Cell<bool>,
    pub last_modified_time: Cell<f32>,
    pub last_save_time: Cell<f32>,
    pub close_on_save: Cell<bool>,
    /// `m_pGameLayer` and the other physics layers.
    pub game_layer: RefCell<Option<LayerRef>>,
    pub tele_layer: RefCell<Option<LayerRef>>,
    pub speedup_layer: RefCell<Option<LayerRef>>,
    pub front_layer: RefCell<Option<LayerRef>>,
    pub switch_layer: RefCell<Option<LayerRef>>,
    pub tune_layer: RefCell<Option<LayerRef>>,
}

pub type MapHandle = Rc<MapShared>;

impl MapShared {
    pub fn new(env: Rc<EditorEnv>) -> MapHandle {
        let m = Rc::new(MapShared {
            env,
            modified: Cell::new(false),
            modified_auto: Cell::new(false),
            last_modified_time: Cell::new(-1.0),
            last_save_time: Cell::new(0.0),
            close_on_save: Cell::new(false),
            game_layer: RefCell::new(None),
            tele_layer: RefCell::new(None),
            speedup_layer: RefCell::new(None),
            front_layer: RefCell::new(None),
            switch_layer: RefCell::new(None),
            tune_layer: RefCell::new(None),
        });
        m.reset_modified_state();
        m
    }

    /// `CEditorMap::OnModify`.
    pub fn on_modify(&self) {
        self.modified.set(true);
        self.modified_auto.set(true);
        self.last_modified_time.set(self.env.global_time());
        // Stop scheduled map closing if the map was modified
        self.close_on_save.set(false);
    }

    /// `CEditorMap::ResetModifiedState`.
    pub fn reset_modified_state(&self) {
        self.modified.set(false);
        self.modified_auto.set(false);
        self.last_modified_time.set(-1.0);
        self.last_save_time.set(self.env.global_time());
    }

    pub fn graphics(&self) -> Option<GfxRef<'_>> {
        self.env.graphics()
    }

    pub fn sound(&self) -> Option<std::cell::Ref<'_, Sound>> {
        self.env.sound.as_ref().map(|s| s.borrow())
    }
}

thread_local! {
    static LENT_GRAPHICS: std::cell::Cell<*mut Graphics> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

/// Runs `f` while `graphics`, borrowed out of the editor's graphics cell,
/// is reachable through [`EditorEnv::graphics`] (the C++ editor reaches
/// `Graphics()` from anywhere).
pub fn with_lent_graphics<R>(graphics: &mut Graphics, f: impl FnOnce() -> R) -> R {
    let old = LENT_GRAPHICS.with(|l| l.replace(graphics as *mut Graphics));
    let r = f();
    LENT_GRAPHICS.with(|l| l.set(old));
    r
}

/// The graphics from [`EditorEnv::graphics`].
pub enum GfxRef<'a> {
    Borrowed(std::cell::RefMut<'a, Graphics>),
    Lent(&'a mut Graphics),
}

impl std::ops::Deref for GfxRef<'_> {
    type Target = Graphics;
    fn deref(&self) -> &Graphics {
        match self {
            GfxRef::Borrowed(g) => g,
            GfxRef::Lent(g) => g,
        }
    }
}

impl std::ops::DerefMut for GfxRef<'_> {
    fn deref_mut(&mut self) -> &mut Graphics {
        match self {
            GfxRef::Borrowed(g) => g,
            GfxRef::Lent(g) => g,
        }
    }
}
