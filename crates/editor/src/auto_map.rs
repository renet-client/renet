//! Port of `auto_map.{h,cpp}`: `CAutomapper`, the rule based tile
//! auto-mapper loaded from `editor/automap/<image>.rules`.
//!
//! The original keeps raw pointers to the current configuration, run and
//! index rule while parsing; they are kept as indices here, which behaves
//! like the original as long as no vector reallocates under a stale
//! pointer (where the original is undefined).
//!
//! `sscanf` leaves a destination untouched when a conversion fails; the
//! original then reads uninitialized members in a few places (`m_Id` of an
//! index rule, `Random`'s value, `Modulo`'s numbers). Those read as `0`
//! here.

use std::cell::RefCell;

use renet_console::linereader::LineReader;
use renet_engine::storage::{Storage, TYPE_ALL};
use renet_map::mapitems::{
    TILE_DEATH, TILE_DFREEZE, TILE_DUNFREEZE, TILE_FREEZE, TILE_LFREEZE, TILE_LUNFREEZE,
    TILE_NOHOOK, TILE_SOLID, TILE_UNFREEZE, TILEFLAG_ROTATE, TILEFLAG_XFLIP, TILEFLAG_YFLIP, Tile,
};
use renet_sound::components::CRand;

use crate::env::MapHandle;
use crate::mapitems::layer::LayerTiles;
use crate::props::AUTOMAP_REFERENCE_NAMES;

thread_local! {
    /// The process-global `rand()` state.
    static RAND: RefCell<CRand> = RefCell::new(CRand::new(1));
}

fn c_rand() -> i32 {
    RAND.with(|r| r.borrow_mut().rand())
}

/// Based on triple32inc from
/// <https://github.com/skeeto/hash-prospector/tree/79a6074062a84907df6e45b756134b74e2956760>.
fn hash_u32(mut num: u32) -> u32 {
    num = num.wrapping_add(1);
    num ^= num >> 17;
    num = num.wrapping_mul(0xed5ad4bb);
    num ^= num >> 11;
    num = num.wrapping_mul(0xac4c1b51);
    num ^= num >> 15;
    num = num.wrapping_mul(0x31848bab);
    num ^= num >> 14;
    num
}

const HASH_MAX: i32 = 65536;

fn hash_location(seed: u32, run: u32, rule: u32, x: u32, y: u32) -> i32 {
    const PRIME: u32 = 31;
    let mut hash: u32 = 1;
    hash = hash.wrapping_mul(PRIME).wrapping_add(hash_u32(seed));
    hash = hash.wrapping_mul(PRIME).wrapping_add(hash_u32(run));
    hash = hash.wrapping_mul(PRIME).wrapping_add(hash_u32(rule));
    hash = hash.wrapping_mul(PRIME).wrapping_add(hash_u32(x));
    hash = hash.wrapping_mul(PRIME).wrapping_add(hash_u32(y));
    hash = hash_u32(hash.wrapping_mul(PRIME)); // Just to double-check that values are well-distributed
    (hash % HASH_MAX as u32) as i32
}

#[derive(Clone, Copy, Debug, Default)]
struct IndexInfo {
    id: i32,
    flag: i32,
    test_flag: bool,
}

const NORULE: i32 = 0;
const INDEX: i32 = 1;
const NOTINDEX: i32 = 2;

#[derive(Clone, Debug)]
struct PosRule {
    x: i32,
    y: i32,
    value: i32,
    index_list: Vec<IndexInfo>,
}

#[derive(Clone, Copy, Debug)]
struct ModuloRule {
    mod_x: i32,
    mod_y: i32,
    offset_x: i32,
    offset_y: i32,
}

#[derive(Clone, Debug)]
struct IndexRule {
    id: i32,
    rules: Vec<PosRule>,
    flag: i32,
    random_probability: f32,
    modulo_rules: Vec<ModuloRule>,
    default_rule: bool,
    skip_empty: bool,
    skip_full: bool,
}

#[derive(Clone, Debug)]
struct Run {
    index_rules: Vec<IndexRule>,
    automap_copy: bool,
}

#[derive(Clone, Debug)]
struct Configuration {
    runs: Vec<Run>,
    /// `char m_aName[128]`.
    name: String,
    start_x: i32,
    start_y: i32,
    end_x: i32,
    end_y: i32,
}

/// A read-only view of a tile layer's tiles.
#[derive(Clone, Copy)]
pub struct TileGrid<'a> {
    pub width: i32,
    pub height: i32,
    pub tiles: &'a [Tile],
}

impl<'a> TileGrid<'a> {
    pub fn of(layer: &'a LayerTiles) -> Self {
        TileGrid {
            width: layer.width,
            height: layer.height,
            tiles: &layer.tiles,
        }
    }

    /// No game layer (`nullptr`): an empty grid.
    pub fn empty() -> Self {
        TileGrid {
            width: 0,
            height: 0,
            tiles: &[],
        }
    }

    fn at(&self, i: i32) -> Tile {
        // the original reads out of bounds for a smaller game layer
        usize::try_from(i)
            .ok()
            .and_then(|i| self.tiles.get(i).copied())
            .unwrap_or_default()
    }
}

/// `CAutomapper`.
#[derive(Clone, Debug, Default)]
pub struct Automapper {
    configs: Vec<Configuration>,
    file_loaded: bool,
}

// ---------------------------------------------------------------------------
// `sscanf` emulation

fn is_c_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// `str_isspace`.
fn str_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t')
}

/// `str_trim_words`.
fn str_trim_words(s: &[u8], mut words: i32) -> &[u8] {
    let at = |i: usize| s.get(i).copied().unwrap_or(0);
    let mut p = 0;
    while at(p) != 0 && str_isspace(at(p)) {
        p += 1;
    }
    while words != 0 && at(p) != 0 {
        if str_isspace(at(p)) && !str_isspace(at(p + 1)) {
            words -= 1;
        }
        p += 1;
    }
    &s[p.min(s.len())..]
}

struct Scanner<'a> {
    s: &'a [u8],
    p: usize,
}

impl<'a> Scanner<'a> {
    fn new(s: &'a [u8]) -> Self {
        Scanner { s, p: 0 }
    }

    fn skip_ws(&mut self) {
        while self.p < self.s.len() && is_c_space(self.s[self.p]) {
            self.p += 1;
        }
    }

    /// A literal word of the format (after skipping whitespace for a
    /// whitespace directive).
    fn literal(&mut self, lit: &[u8]) -> bool {
        if self.s[self.p..].starts_with(lit) {
            self.p += lit.len();
            true
        } else {
            false
        }
    }

    /// `%d`.
    fn int(&mut self) -> Option<i32> {
        self.skip_ws();
        let start = self.p;
        let mut p = self.p;
        let mut neg = false;
        if p < self.s.len() && (self.s[p] == b'+' || self.s[p] == b'-') {
            neg = self.s[p] == b'-';
            p += 1;
        }
        let digits = p;
        let mut v: i64 = 0;
        while p < self.s.len() && self.s[p].is_ascii_digit() {
            v = v
                .saturating_mul(10)
                .saturating_add((self.s[p] - b'0') as i64);
            p += 1;
        }
        if p == digits {
            self.p = start;
            return None;
        }
        self.p = p;
        Some((if neg { -v } else { v }) as i32)
    }

    /// `%127s`.
    fn word(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.p;
        while self.p < self.s.len() && !is_c_space(self.s[self.p]) && self.p - start < 127 {
            self.p += 1;
        }
        if self.p == start {
            return None;
        }
        Some(String::from_utf8_lossy(&self.s[start..self.p]).into_owned())
    }

    /// `%f`.
    fn float(&mut self) -> Option<f32> {
        self.skip_ws();
        let s = self.s;
        let start = self.p;
        let mut p = self.p;
        if p < s.len() && (s[p] == b'+' || s[p] == b'-') {
            p += 1;
        }
        let lower = |i: usize| s.get(i).map(|c| c.to_ascii_lowercase()).unwrap_or(0);
        let word_at = |i: usize, w: &[u8]| (0..w.len()).all(|k| lower(i + k) == w[k]);
        if word_at(p, b"inf") {
            p += if word_at(p, b"infinity") { 8 } else { 3 };
        } else if word_at(p, b"nan") {
            p += 3;
        } else {
            let mantissa = p;
            while p < s.len() && s[p].is_ascii_digit() {
                p += 1;
            }
            let int_digits = p - mantissa;
            let mut frac_digits = 0;
            if p < s.len() && s[p] == b'.' {
                p += 1;
                let f = p;
                while p < s.len() && s[p].is_ascii_digit() {
                    p += 1;
                }
                frac_digits = p - f;
            }
            if int_digits + frac_digits == 0 {
                self.p = start;
                return None;
            }
            if p < s.len() && (s[p] == b'e' || s[p] == b'E') {
                let mut e = p + 1;
                if e < s.len() && (s[e] == b'+' || s[e] == b'-') {
                    e += 1;
                }
                let ed = e;
                while e < s.len() && s[e].is_ascii_digit() {
                    e += 1;
                }
                if e > ed {
                    p = e;
                }
            }
        }
        let text = String::from_utf8_lossy(&s[start..p]).to_ascii_lowercase();
        let v = text.parse::<f32>().unwrap_or(0.0);
        self.p = p;
        Some(v)
    }

    /// `%c`.
    fn chr(&mut self) -> Option<u8> {
        let c = self.s.get(self.p).copied()?;
        self.p += 1;
        Some(c)
    }
}

/// `str_copy(Dst, Src, Size)` for a size taken from the source length.
fn str_copy_n(src: &[u8], size: usize) -> String {
    if size == 0 {
        return String::new();
    }
    let mut n = (size - 1).min(src.len());
    // `str_utf8_fix_truncation`
    while n > 0 && std::str::from_utf8(&src[..n]).is_err() {
        n -= 1;
    }
    String::from_utf8_lossy(&src[..n]).into_owned()
}

impl Automapper {
    /// `Load`.
    #[allow(clippy::unnecessary_unwrap)]
    pub fn load(&mut self, storage: &Storage, tile_name: &str) {
        let path = format!("editor/automap/{tile_name}.rules");
        if !storage.file_exists(&path, TYPE_ALL) {
            return; // Avoid error message if no rules exist
        }

        let Some(mut reader) = storage
            .read_file(&path, TYPE_ALL)
            .and_then(LineReader::open)
        else {
            log::error!(target: "editor/automap", "Failed to load rules from '{path}'");
            return;
        };

        let mut current_conf: Option<usize> = None;
        let mut current_run: Option<(usize, usize)> = None;
        let mut current_index: Option<(usize, usize, usize)> = None;

        // read each line
        while let Some(line) = reader.next() {
            let line = line.to_vec();
            // skip blank/empty lines as well as comments
            let first = line.first().copied().unwrap_or(0);
            if line.is_empty() || matches!(first, b'#' | b'\n' | b'\r' | b'\t' | b'\x0b' | b' ') {
                continue;
            }

            if first == b'[' {
                // new configuration, get the name
                let rest = &line[1..];
                self.configs.push(Configuration {
                    runs: Vec::new(),
                    name: str_copy_n(rest, 128.min(rest.len())),
                    start_x: 0,
                    start_y: 0,
                    end_x: 0,
                    end_y: 0,
                });
                let conf = self.configs.len() - 1;
                current_conf = Some(conf);

                // add start run
                self.configs[conf].runs.push(Run {
                    index_rules: Vec::new(),
                    automap_copy: true,
                });
                current_run = Some((conf, self.configs[conf].runs.len() - 1));
            } else if line.starts_with(b"NewRun") && current_conf.is_some() {
                // add new run
                let conf = current_conf.unwrap();
                self.configs[conf].runs.push(Run {
                    index_rules: Vec::new(),
                    automap_copy: true,
                });
                current_run = Some((conf, self.configs[conf].runs.len() - 1));
            } else if line.starts_with(b"Index") && current_run.is_some() {
                // new index
                let mut sc = Scanner::new(&line);
                sc.literal(b"Index");
                let id = sc.int();
                let (o1, o2, o3) = if id.is_some() {
                    let o1 = sc.word();
                    let o2 = o1.as_ref().and_then(|_| sc.word());
                    let o3 = o2.as_ref().and_then(|_| sc.word());
                    (o1, o2, o3)
                } else {
                    (None, None, None)
                };

                let mut rule = IndexRule {
                    id: id.unwrap_or(0),
                    rules: Vec::new(),
                    flag: 0,
                    random_probability: 1.0,
                    modulo_rules: Vec::new(),
                    default_rule: true,
                    skip_empty: false,
                    skip_full: false,
                };
                for o in [&o1, &o2, &o3].into_iter().flatten() {
                    rule.flag = self.check_index_flag(rule.flag, o, false);
                }

                // add the index rule object and make it current
                let (c, r) = current_run.unwrap();
                let rules = &mut self.configs[c].runs[r].index_rules;
                rules.push(rule);
                current_index = Some((c, r, rules.len() - 1));
            } else if line.starts_with(b"Pos") && current_index.is_some() {
                let mut x = 0;
                let mut y = 0;
                let mut value_str = String::new();
                let mut value = NORULE;
                let mut new_index_list = Vec::new();

                {
                    let mut sc = Scanner::new(&line);
                    sc.literal(b"Pos");
                    if let Some(v) = sc.int() {
                        x = v;
                        if let Some(v) = sc.int() {
                            y = v;
                            if let Some(w) = sc.word() {
                                value_str = w;
                            }
                        }
                    }
                }

                if value_str == "EMPTY" {
                    value = INDEX;
                    new_index_list.push(IndexInfo::default());
                } else if value_str == "FULL" {
                    value = NOTINDEX;
                    new_index_list.push(IndexInfo::default());
                } else if value_str == "INDEX" || value_str == "NOTINDEX" {
                    value = if value_str == "INDEX" {
                        INDEX
                    } else {
                        NOTINDEX
                    };

                    let mut word = 4;
                    loop {
                        let mut info = IndexInfo::default();
                        let mut o = [String::new(), String::new(), String::new(), String::new()];
                        {
                            let mut sc = Scanner::new(str_trim_words(&line, word));
                            if let Some(id) = sc.int() {
                                info.id = id;
                                for s in &mut o {
                                    match sc.word() {
                                        Some(w) => *s = w,
                                        None => break,
                                    }
                                }
                            }
                        }

                        info.flag = 0;
                        info.test_flag = false;

                        if o[0] == "OR" {
                            new_index_list.push(info);
                            word += 2;
                            continue;
                        } else if !o[0].is_empty() {
                            info.flag = self.check_index_flag(info.flag, &o[0], true);
                            info.test_flag = !(info.flag == 0 && o[0] != "NONE");
                        } else {
                            new_index_list.push(info);
                            break;
                        }

                        if o[1] == "OR" {
                            new_index_list.push(info);
                            word += 3;
                            continue;
                        } else if !o[1].is_empty() && info.flag != 0 {
                            info.flag = self.check_index_flag(info.flag, &o[1], false);
                        } else {
                            new_index_list.push(info);
                            break;
                        }

                        if o[2] == "OR" {
                            new_index_list.push(info);
                            word += 4;
                            continue;
                        } else if !o[2].is_empty() && info.flag != 0 {
                            info.flag = self.check_index_flag(info.flag, &o[2], false);
                        } else {
                            new_index_list.push(info);
                            break;
                        }

                        if o[3] == "OR" {
                            new_index_list.push(info);
                            word += 5;
                            continue;
                        } else {
                            new_index_list.push(info);
                            break;
                        }
                    }
                }

                if value != NORULE {
                    let (c, r, i) = current_index.unwrap();
                    let index = &mut self.configs[c].runs[r].index_rules[i];
                    if x == 0 && y == 0 {
                        for info in &new_index_list {
                            if info.id == 0 && value == INDEX {
                                // Skip full tiles if we have a rule "POS 0 0 INDEX 0"
                                // because that forces the tile to be empty
                                index.skip_full = true;
                            } else if (info.id > 0 && value == INDEX)
                                || (info.id == 0 && value == NOTINDEX)
                            {
                                // Skip empty tiles if we have a rule "POS 0 0 INDEX i" where i > 0
                                // or if we have a rule "POS 0 0 NOTINDEX 0"
                                index.skip_empty = true;
                            }
                        }
                    }
                    index.rules.push(PosRule {
                        x,
                        y,
                        value,
                        index_list: new_index_list,
                    });

                    if let Some(conf) = current_conf {
                        let conf = &mut self.configs[conf];
                        conf.start_x = conf.start_x.min(x);
                        conf.start_y = conf.start_y.min(y);
                        conf.end_x = conf.end_x.max(x);
                        conf.end_y = conf.end_y.max(y);
                    }
                }
            } else if line.starts_with(b"Random") && current_index.is_some() {
                let mut value = 0.0f32;
                let mut specifier = b' ';
                let mut sc = Scanner::new(&line);
                sc.literal(b"Random");
                if let Some(v) = sc.float() {
                    value = v;
                    if let Some(c) = sc.chr() {
                        specifier = c;
                    }
                }
                let (c, r, i) = current_index.unwrap();
                let index = &mut self.configs[c].runs[r].index_rules[i];
                if specifier == b'%' {
                    index.random_probability = value / 100.0;
                } else {
                    index.random_probability = 1.0 / value;
                }
            } else if line.starts_with(b"Modulo") && current_index.is_some() {
                let mut v = [0i32; 4];
                let mut sc = Scanner::new(&line);
                sc.literal(b"Modulo");
                for n in &mut v {
                    match sc.int() {
                        Some(x) => *n = x,
                        None => break,
                    }
                }
                let mut rule = ModuloRule {
                    mod_x: v[0],
                    mod_y: v[1],
                    offset_x: v[2],
                    offset_y: v[3],
                };
                if rule.mod_x == 0 {
                    rule.mod_x = 1;
                }
                if rule.mod_y == 0 {
                    rule.mod_y = 1;
                }
                let (c, r, i) = current_index.unwrap();
                self.configs[c].runs[r].index_rules[i]
                    .modulo_rules
                    .push(rule);
            } else if line.starts_with(b"NoDefaultRule") && current_index.is_some() {
                let (c, r, i) = current_index.unwrap();
                self.configs[c].runs[r].index_rules[i].default_rule = false;
            } else if line.starts_with(b"NoLayerCopy") && current_run.is_some() {
                let (c, r) = current_run.unwrap();
                self.configs[c].runs[r].automap_copy = false;
            }
        }

        // add default rule for Pos 0 0 if there is none
        for config in &mut self.configs {
            for run in &mut config.runs {
                for index_rule in &mut run.index_rules {
                    let mut found = false;

                    // Search for the exact rule "POS 0 0 INDEX 0" which corresponds to the default rule
                    for rule in &index_rule.rules {
                        if rule.x == 0 && rule.y == 0 && rule.value == INDEX {
                            for index in &rule.index_list {
                                if index.id == 0 {
                                    found = true;
                                }
                            }
                            break;
                        }

                        if found {
                            break;
                        }
                    }

                    // If the default rule was not found, and we require it, then add it
                    if !found && index_rule.default_rule {
                        index_rule.rules.push(PosRule {
                            x: 0,
                            y: 0,
                            value: NOTINDEX,
                            index_list: vec![IndexInfo::default()],
                        });

                        index_rule.skip_empty = true;
                        index_rule.skip_full = false;
                    }

                    if index_rule.skip_empty && index_rule.skip_full {
                        index_rule.skip_empty = false;
                        index_rule.skip_full = false;
                    }
                }
            }
        }

        log::trace!(target: "editor/automap", "Loaded '{path}'");
        self.file_loaded = true;
    }

    /// `Unload`.
    pub fn unload(&mut self) {
        self.file_loaded = false;
        self.configs.clear();
    }

    /// `CheckIndexFlag`.
    fn check_index_flag(&self, mut flag: i32, s: &str, check_none: bool) -> i32 {
        match s {
            "XFLIP" => flag |= TILEFLAG_XFLIP,
            "YFLIP" => flag |= TILEFLAG_YFLIP,
            "ROTATE" => flag |= TILEFLAG_ROTATE,
            "NONE" if check_none => flag = 0,
            _ => {}
        }
        flag
    }

    /// `ConfigNamesNum`.
    pub fn config_names_num(&self) -> i32 {
        self.configs.len() as i32
    }

    /// `GetConfigName`.
    pub fn config_name(&self, index: i32) -> &str {
        if index < 0 || index >= self.configs.len() as i32 {
            return "(unknown)";
        }
        &self.configs[index as usize].name
    }

    /// The `m_aName` buffer of a configuration, the list box item id of
    /// `PopupSelectAutomapperConfig`.
    pub fn config_name_ref(&self, index: usize) -> &String {
        &self.configs[index].name
    }

    /// `IsLoaded`.
    pub fn is_loaded(&self) -> bool {
        self.file_loaded
    }

    /// `ProceedLocalized`. `readonly` is the layer's `m_Readonly`.
    #[allow(clippy::too_many_arguments)]
    pub fn proceed_localized(
        &self,
        map: &MapHandle,
        layer: &mut LayerTiles,
        readonly: bool,
        game_layer: TileGrid<'_>,
        reference_id: i32,
        config_id: i32,
        seed: i32,
        x: i32,
        y: i32,
        mut width: i32,
        mut height: i32,
    ) {
        if !self.file_loaded || readonly || config_id < 0 || config_id >= self.configs.len() as i32
        {
            return;
        }

        if width < 0 {
            width = layer.width;
        }
        if height < 0 {
            height = layer.height;
        }

        let conf = &self.configs[config_id as usize];
        let clamp = |v: i32, hi: i32| v.max(0).min(hi);

        let commit_from_x = clamp(x + conf.start_x, layer.width);
        let commit_from_y = clamp(y + conf.start_y, layer.height);
        let commit_to_x = clamp(x + width + conf.end_x, layer.width);
        let commit_to_y = clamp(y + height + conf.end_y, layer.height);

        let update_from_x = clamp(x + 3 * conf.start_x, layer.width);
        let update_from_y = clamp(y + 3 * conf.start_y, layer.height);
        let update_to_x = clamp(x + width + 3 * conf.end_x, layer.width);
        let update_to_y = clamp(y + height + 3 * conf.end_y, layer.height);

        let uw = update_to_x - update_from_x;
        let uh = update_to_y - update_from_y;
        let mut update_layer = LayerTiles::new(uw, uh);
        let mut update_game = LayerTiles::new(uw, uh);

        for y in update_from_y..update_to_y {
            for x in update_from_x..update_to_x {
                let i_in = (y * layer.width + x) as usize;
                let i_out = ((y - update_from_y) * uw + x - update_from_x) as usize;
                let t = layer.tiles[i_in];
                update_layer.tiles[i_out].index = t.index;
                update_layer.tiles[i_out].flags = t.flags;

                if x >= game_layer.width || y >= game_layer.height {
                    continue;
                }

                let g = game_layer.at(y * game_layer.width + x);
                update_game.tiles[i_out].index = g.index;
                update_game.tiles[i_out].flags = g.flags;
            }
        }

        self.proceed(
            map,
            &mut update_layer,
            false,
            TileGrid::of(&update_game),
            reference_id,
            config_id,
            seed,
            update_from_x,
            update_from_y,
        );

        for y in commit_from_y..commit_to_y {
            for x in commit_from_x..commit_to_x {
                let i_in = ((y - update_from_y) * uw + x - update_from_x) as usize;
                let i_out = (y * layer.width + x) as usize;
                let t_in = update_layer.tiles[i_in];
                let previous = layer.tiles[i_out];
                layer.tiles[i_out].index = t_in.index;
                layer.tiles[i_out].flags = t_in.flags;
                let current = layer.tiles[i_out];
                layer.record_state_change(x, y, previous, current);
            }
        }
    }

    /// `AutoMap`. `read_layer` `None` reads `layer` itself.
    #[allow(clippy::too_many_arguments)]
    fn auto_map(
        &self,
        map: &MapHandle,
        layer: &mut LayerTiles,
        read_layer: Option<TileGrid<'_>>,
        run: &Run,
        run_index: usize,
        is_filterable: bool,
        seed: i32,
        seed_offset_x: i32,
        seed_offset_y: i32,
    ) {
        let layer_width = layer.width;
        let layer_height = layer.height;
        let read = |layer: &LayerTiles, i: i32| match &read_layer {
            Some(g) => g.at(i),
            None => layer.tiles[i as usize],
        };

        for y in 0..layer_height {
            for x in 0..layer_width {
                let ti = y * layer_width + x;
                map.on_modify();

                for (i, index_rule) in run.index_rules.iter().enumerate() {
                    let read_tile = read(layer, ti);
                    if read_tile.index == 0 {
                        if layer.tiles[ti as usize].index != 0 && is_filterable {
                            // TODO: This is a lazy workaround
                            let previous = layer.tiles[ti as usize];
                            layer.tiles[ti as usize].index = 0;
                            layer.tiles[ti as usize].flags = index_rule.flag as u8;
                            let current = layer.tiles[ti as usize];
                            layer.record_state_change(x, y, previous, current);
                            continue;
                        }

                        if index_rule.skip_empty {
                            // skip empty tiles
                            continue;
                        }
                    }
                    if index_rule.skip_full && read_tile.index != 0 {
                        // skip full tiles
                        continue;
                    }

                    let mut respect_rules = true;
                    for rule in &index_rule.rules {
                        if !respect_rules {
                            break;
                        }
                        let check_x = x + rule.x;
                        let check_y = y + rule.y;
                        let (check_index, check_flags) = if check_x >= 0
                            && check_x < layer_width
                            && check_y >= 0
                            && check_y < layer_height
                        {
                            let t = read(layer, check_y * layer_width + check_x);
                            (
                                t.index as i32,
                                t.flags as i32
                                    & (TILEFLAG_ROTATE | TILEFLAG_XFLIP | TILEFLAG_YFLIP),
                            )
                        } else {
                            (-1, 0)
                        };

                        let matches = |index: &IndexInfo| {
                            check_index == index.id
                                && (!index.test_flag || check_flags == index.flag)
                        };
                        if rule.value == INDEX {
                            respect_rules = rule.index_list.iter().any(matches);
                        } else if rule.value == NOTINDEX && rule.index_list.iter().any(matches) {
                            respect_rules = false;
                        }
                    }

                    let passes_modulo_check = index_rule.modulo_rules.is_empty()
                        || index_rule.modulo_rules.iter().any(|m| {
                            x.wrapping_add(seed_offset_x)
                                .wrapping_add(m.offset_x)
                                .wrapping_rem(m.mod_x)
                                == 0
                                && y.wrapping_add(seed_offset_y)
                                    .wrapping_add(m.offset_y)
                                    .wrapping_rem(m.mod_y)
                                    == 0
                        });

                    if respect_rules
                        && passes_modulo_check
                        && (index_rule.random_probability >= 1.0
                            || (hash_location(
                                seed as u32,
                                run_index as u32,
                                i as u32,
                                x.wrapping_add(seed_offset_x) as u32,
                                y.wrapping_add(seed_offset_y) as u32,
                            ) as f32)
                                < HASH_MAX as f32 * index_rule.random_probability)
                    {
                        let previous = layer.tiles[ti as usize];
                        layer.tiles[ti as usize].index = index_rule.id as u8;
                        layer.tiles[ti as usize].flags = index_rule.flag as u8;
                        let current = layer.tiles[ti as usize];
                        layer.record_state_change(x, y, previous, current);
                    }
                }
            }
        }
    }

    /// `Proceed`. `readonly` is the layer's `m_Readonly`.
    #[allow(clippy::too_many_arguments)]
    pub fn proceed(
        &self,
        map: &MapHandle,
        layer: &mut LayerTiles,
        readonly: bool,
        game_layer: TileGrid<'_>,
        reference_id: i32,
        config_id: i32,
        mut seed: i32,
        seed_offset_x: i32,
        seed_offset_y: i32,
    ) {
        if !self.file_loaded || readonly || config_id < 0 || config_id >= self.configs.len() as i32
        {
            return;
        }

        if seed == 0 {
            seed = c_rand();
        }

        let conf = &self.configs[config_id as usize];
        layer.clear_history();

        let layer_width = layer.width;
        let layer_height = layer.height;

        const TILE_INDEX: [i32; 9] = [
            TILE_SOLID,
            TILE_DEATH,
            TILE_NOHOOK,
            TILE_FREEZE,
            TILE_UNFREEZE,
            TILE_DFREEZE,
            TILE_DUNFREEZE,
            TILE_LFREEZE,
            TILE_LUNFREEZE,
        ];
        const _: () = assert!(AUTOMAP_REFERENCE_NAMES.len() == TILE_INDEX.len() + 1);

        // for every run: copy tiles, automap, overwrite tiles
        for (h, run) in conf.runs.iter().enumerate() {
            let is_filterable = h == 0 && reference_id >= 0;

            // don't make copy if it's requested
            if run.automap_copy {
                let mut copied =
                    vec![Tile::default(); (layer_width * layer_height).max(0) as usize];

                let (buffer, loop_width, loop_height) = if is_filterable {
                    (
                        game_layer,
                        game_layer.width.min(layer_width),
                        game_layer.height.min(layer_height),
                    )
                } else {
                    (TileGrid::of(layer), layer_width, layer_height)
                };

                for y in 0..loop_height {
                    for x in 0..loop_width {
                        let t_in = buffer.at(y * buffer.width + x);
                        let out = &mut copied[(y * layer_width + x) as usize];
                        let reference = TILE_INDEX
                            .get((reference_id - 1).max(0) as usize)
                            .copied()
                            .unwrap_or(0);
                        if h == 0 && reference_id >= 1 && t_in.index as i32 != reference {
                            out.index = 0;
                        } else {
                            out.index = t_in.index;
                        }
                        out.flags = t_in.flags;
                    }
                }

                let grid = TileGrid {
                    width: layer_width,
                    height: layer_height,
                    tiles: &copied,
                };
                self.auto_map(
                    map,
                    layer,
                    Some(grid),
                    run,
                    h,
                    is_filterable,
                    seed,
                    seed_offset_x,
                    seed_offset_y,
                );
            } else {
                let read = if is_filterable {
                    Some(game_layer)
                } else {
                    None
                };
                self.auto_map(
                    map,
                    layer,
                    read,
                    run,
                    h,
                    is_filterable,
                    seed,
                    seed_offset_x,
                    seed_offset_y,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_words() {
        assert_eq!(str_trim_words(b"Pos 0 1 INDEX 5 OR 6", 4), b"5 OR 6");
        assert_eq!(str_trim_words(b"Pos 0 1 INDEX 5 OR 6", 6), b"6");
        assert_eq!(str_trim_words(b"  a  b", 1), b"b");
    }

    #[test]
    fn scan_random() {
        let mut sc = Scanner::new(b"Random 50%");
        sc.literal(b"Random");
        assert_eq!(sc.float(), Some(50.0));
        assert_eq!(sc.chr(), Some(b'%'));
    }

    #[test]
    fn hash_location_matches_cpp() {
        // values from the original `HashLocation` compiled with gcc
        assert_eq!(hash_location(1, 0, 3, 5, 7), 26146);
        assert_eq!(hash_location(12345, 2, 9, -4i32 as u32, 100), 36860);
        assert_eq!(hash_location(0xffff_ffff, 1, 0, 0, 0), 24804);
    }

    #[test]
    fn config_name_drops_last_char() {
        assert_eq!(str_copy_n(b"Default]", 8), "Default");
    }
}

// ---------------------------------------------------------------------------
// Editor glue

use std::rc::Rc;

use crate::editor::Editor;
use crate::mapitems::layer::{Layer, LayerRef};

impl Editor {
    /// Calls `f` with the tile layer `layer` (mutably) and
    /// `Map()->m_pGameLayer` (read-only).
    fn with_layer_and_game_layer<R>(
        &self,
        layer: &LayerRef,
        f: impl FnOnce(&mut Layer, TileGrid<'_>) -> R,
    ) -> R {
        match self.map().game_layer() {
            Some(g) if !Rc::ptr_eq(&g, layer) => {
                let g = g.borrow();
                let mut l = layer.borrow_mut();
                match g.tiles() {
                    Some(t) => f(&mut l, TileGrid::of(t)),
                    None => f(&mut l, TileGrid::empty()),
                }
            }
            Some(g) => {
                let (width, height, tiles) = {
                    let g = g.borrow();
                    let t = g.tiles().unwrap();
                    (t.width, t.height, t.tiles.clone())
                };
                let grid = TileGrid {
                    width,
                    height,
                    tiles: &tiles,
                };
                f(&mut layer.borrow_mut(), grid)
            }
            None => f(&mut layer.borrow_mut(), TileGrid::empty()),
        }
    }

    /// `Map()->m_vpImages[m_Image]->m_Automapper.ProceedLocalized(this,
    /// Map()->m_pGameLayer.get(), m_AutomapperReference, m_AutomapperConfig,
    /// m_Seed, x, y, w, h)`.
    pub(crate) fn automapper_proceed_localized(
        &self,
        layer: &LayerRef,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) {
        let image = layer.borrow().tiles().unwrap().image;
        let Some(img) = self.map().images.get(image as usize).cloned() else {
            return;
        };
        let img = img.borrow();
        self.with_layer_and_game_layer(layer, |l, game| {
            let map = l.map.clone();
            let readonly = l.readonly;
            let t = l.tiles_mut().unwrap();
            let (reference, config, seed) = (t.automapper_reference, t.automapper_config, t.seed);
            img.automapper
                .proceed_localized(&map, t, readonly, game, reference, config, seed, x, y, w, h);
        });
    }

    /// `Map()->m_vpImages[m_Image]->m_Automapper.Proceed(this,
    /// Map()->m_pGameLayer.get(), m_AutomapperReference, m_AutomapperConfig,
    /// m_Seed)`.
    pub(crate) fn automapper_proceed(&self, layer: &LayerRef) {
        let image = layer.borrow().tiles().unwrap().image;
        let Some(img) = self.map().images.get(image as usize).cloned() else {
            return;
        };
        let img = img.borrow();
        self.with_layer_and_game_layer(layer, |l, game| {
            let map = l.map.clone();
            let readonly = l.readonly;
            let t = l.tiles_mut().unwrap();
            let (reference, config, seed) = (t.automapper_reference, t.automapper_config, t.seed);
            img.automapper
                .proceed(&map, t, readonly, game, reference, config, seed, 0, 0);
        });
    }
}
