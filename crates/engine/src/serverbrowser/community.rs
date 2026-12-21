//! Communities (`CCommunity`, `CCommunityCountry`, `CCommunityType`,
//! `CCommunityServer` of `engine/serverbrowser.h` and
//! `engine/client/serverbrowser.h`) and the community filter lists
//! (`CFavoriteCommunityFilterList`, `CExcludedCommunity*FilterList`).
//!
//! The country/type filter lists read the community cache
//! (`ICommunityCache::CountryTypeFilterKey`/`SelectableCountries`/
//! `SelectableTypes`); their methods take that as a [`FilterKeyView`].

use std::collections::{BTreeMap, BTreeSet, HashSet};

use renet_net::addr::NetAddr;

use crate::serverinfo::{
    MAX_COMMUNITY_COUNTRY_LENGTH, MAX_COMMUNITY_ID_LENGTH, MAX_COMMUNITY_TYPE_LENGTH,
    MAX_MAP_LENGTH, RankState,
};
use crate::strutil::copy_trunc_str;

pub const COMMUNITY_DDNET: &str = "ddnet";
pub const COMMUNITY_NONE: &str = "none";
pub const COMMUNITY_COUNTRY_NONE: &str = "none";
pub const COMMUNITY_TYPE_NONE: &str = "None";
/// Country/type filter key that affects all communities.
pub const COMMUNITY_ALL: &str = "all";

/// `CCommunityCountryServer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityCountryServer {
    pub address: NetAddr,
    pub type_name: String,
}

/// `CCommunityCountry`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityCountry {
    pub name: String,
    /// ISO 3166-1 numeric.
    pub flag_id: i32,
    pub servers: Vec<CommunityCountryServer>,
}

impl CommunityCountry {
    pub fn new(name: &str, flag_id: i32) -> Self {
        CommunityCountry {
            name: copy_trunc_str(name, MAX_COMMUNITY_COUNTRY_LENGTH),
            flag_id,
            servers: Vec::new(),
        }
    }
}

/// `CCommunityType`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityType {
    pub name: String,
}

impl CommunityType {
    pub fn new(name: &str) -> Self {
        CommunityType {
            name: copy_trunc_str(name, MAX_COMMUNITY_TYPE_LENGTH),
        }
    }
}

/// `CCommunity`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Community {
    pub id: String,
    pub name: String,
    pub icon_sha256: Option<[u8; 32]>,
    pub icon_url: String,
    pub countries: Vec<CommunityCountry>,
    pub types: Vec<CommunityType>,
    pub num_players: i32,
    pub has_finishes: bool,
    pub finished_maps: HashSet<String>,
}

impl Community {
    pub fn new(id: &str, name: &str, icon_sha256: Option<[u8; 32]>, icon_url: &str) -> Self {
        Community {
            id: copy_trunc_str(id, MAX_COMMUNITY_ID_LENGTH),
            name: copy_trunc_str(name, 64),
            icon_sha256,
            icon_url: copy_trunc_str(icon_url, 128),
            countries: Vec::new(),
            types: Vec::new(),
            num_players: 0,
            has_finishes: false,
            finished_maps: HashSet::new(),
        }
    }

    /// `HasCountry`.
    pub fn has_country(&self, name: &str) -> bool {
        self.countries.iter().any(|c| c.name == name)
    }

    /// `HasType`.
    pub fn has_type(&self, name: &str) -> bool {
        self.types.iter().any(|t| t.name == name)
    }

    /// `HasRanks`.
    pub fn has_ranks(&self) -> bool {
        self.has_finishes
    }

    /// `HasRank`.
    pub fn has_rank(&self, map: &str) -> RankState {
        if !self.has_ranks() {
            return RankState::Unavailable;
        }
        let needle = copy_trunc_str(map, MAX_MAP_LENGTH);
        if self.finished_maps.contains(&needle) {
            RankState::Ranked
        } else {
            RankState::Unranked
        }
    }
}

/// `CCommunityServer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityServer {
    pub community_id: String,
    pub country_name: String,
    pub type_name: String,
}

/// What the country/type filter lists read from the community cache.
#[derive(Clone, Copy, Debug)]
pub struct FilterKeyView<'a> {
    /// `CountryTypeFilterKey`.
    pub key: &'a str,
    /// The names of `SelectableCountries` or `SelectableTypes`.
    pub selectable: &'a [String],
}

fn is_subset_equals(left: &[String], right: &BTreeSet<String>) -> bool {
    left.len() <= right.len() && left.iter().all(|n| right.contains(n))
}

fn id_key(s: &str) -> String {
    copy_trunc_str(s, MAX_COMMUNITY_ID_LENGTH)
}

/// `CFavoriteCommunityFilterList`: favorite community ids in the order they
/// were added, at most 5.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoriteCommunityFilterList {
    entries: Vec<String>,
}

impl FavoriteCommunityFilterList {
    /// `Add`: moves an existing id to the end; drops the oldest one past 5.
    pub fn add(&mut self, id: &str) {
        self.remove(id);
        const MAX: usize = 5;
        if self.entries.len() >= MAX {
            assert!(
                self.entries.len() == MAX,
                "Maximum number of communities can never be exceeded"
            );
            self.entries.remove(0);
        }
        self.entries.push(id_key(id));
    }

    pub fn remove(&mut self, id: &str) {
        let id = id_key(id);
        if let Some(i) = self.entries.iter().position(|e| *e == id) {
            self.entries.remove(i);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// `Filtered`: true for favorites.
    pub fn filtered(&self, id: &str) -> bool {
        let id = id_key(id);
        self.entries.contains(&id)
    }

    pub fn empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `Clean`: keeps only ids of known communities.
    pub fn clean(&mut self, allowed: &[Community]) {
        self.entries.retain(|e| allowed.iter().any(|c| c.id == *e));
    }

    /// `Save`.
    pub fn save_lines(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|id| format!("add_favorite_community \"{id}\""))
            .collect()
    }

    /// `Entries`.
    pub fn entries(&self) -> &[String] {
        &self.entries
    }
}

/// `CExcludedCommunityFilterList`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExcludedCommunityFilterList {
    entries: BTreeSet<String>,
}

impl ExcludedCommunityFilterList {
    pub fn add(&mut self, id: &str) {
        self.entries.insert(id_key(id));
    }

    pub fn remove(&mut self, id: &str) {
        self.entries.remove(&id_key(id));
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn filtered(&self, id: &str) -> bool {
        self.entries.contains(&id_key(id))
    }

    pub fn empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `Clean`: unknown ids go; excluding every community clears the list.
    pub fn clean(&mut self, allowed: &[Community]) {
        self.entries.retain(|e| allowed.iter().any(|c| c.id == *e));
        if self.entries.len() == allowed.len() {
            self.entries.clear();
        }
    }

    pub fn save_lines(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|id| format!("add_excluded_community \"{id}\""))
            .collect()
    }

    pub fn entries(&self) -> &BTreeSet<String> {
        &self.entries
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Country,
    Type,
}

/// `CExcludedCommunityCountryFilterList` / `CExcludedCommunityTypeFilterList`:
/// excluded names per community id (or `all`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExcludedNameFilterList {
    kind: Kind,
    entries: BTreeMap<String, BTreeSet<String>>,
}

impl ExcludedNameFilterList {
    pub fn countries() -> Self {
        ExcludedNameFilterList {
            kind: Kind::Country,
            entries: BTreeMap::new(),
        }
    }

    pub fn types() -> Self {
        ExcludedNameFilterList {
            kind: Kind::Type,
            entries: BTreeMap::new(),
        }
    }

    fn name_key(&self, name: &str) -> String {
        copy_trunc_str(
            name,
            if self.kind == Kind::Country {
                MAX_COMMUNITY_COUNTRY_LENGTH
            } else {
                MAX_COMMUNITY_TYPE_LENGTH
            },
        )
    }

    /// `Add(name)`: for the current filter key; if every selectable entry is
    /// already excluded, those exclusions are dropped first.
    pub fn add(&mut self, name: &str, view: FilterKeyView<'_>) {
        if let Some(set) = self.entries.get_mut(&id_key(view.key))
            && is_subset_equals(view.selectable, set)
        {
            for s in view.selectable {
                set.remove(s);
            }
        }
        self.add_for(view.key, name);
    }

    /// `Add(community_id, name)`.
    pub fn add_for(&mut self, community_id: &str, name: &str) {
        let n = self.name_key(name);
        self.entries
            .entry(id_key(community_id))
            .or_default()
            .insert(n);
    }

    /// `Remove(name)`.
    pub fn remove(&mut self, name: &str, view: FilterKeyView<'_>) {
        self.remove_for(view.key, name);
    }

    /// `Remove(community_id, name)`.
    pub fn remove_for(&mut self, community_id: &str, name: &str) {
        let n = self.name_key(name);
        if let Some(set) = self.entries.get_mut(&id_key(community_id)) {
            set.remove(&n);
        }
    }

    /// `Clear`: the entries of the current filter key.
    pub fn clear(&mut self, view: FilterKeyView<'_>) {
        if let Some(set) = self.entries.get_mut(&id_key(view.key)) {
            set.clear();
        }
    }

    /// `Filtered`.
    pub fn filtered(&self, name: &str, view: FilterKeyView<'_>) -> bool {
        let Some(set) = self.entries.get(&id_key(view.key)) else {
            return false;
        };
        !is_subset_equals(view.selectable, set) && set.contains(&self.name_key(name))
    }

    /// `Empty`.
    pub fn empty(&self, view: FilterKeyView<'_>) -> bool {
        match self.entries.get(&id_key(view.key)) {
            None => true,
            Some(set) => set.is_empty() || is_subset_equals(view.selectable, set),
        }
    }

    fn has(&self, c: &Community, name: &str) -> bool {
        match self.kind {
            Kind::Country => c.has_country(name),
            Kind::Type => c.has_type(name),
        }
    }

    fn count(&self, c: &Community) -> usize {
        match self.kind {
            Kind::Country => c.countries.len(),
            Kind::Type => c.types.len(),
        }
    }

    /// `Clean`.
    pub fn clean(&mut self, allowed: &[Community]) {
        self.entries
            .retain(|id, _| id == COMMUNITY_ALL || allowed.iter().any(|c| c.id == *id));
        for c in allowed {
            let kind = self.kind;
            let has = |name: &str| match kind {
                Kind::Country => c.has_country(name),
                Kind::Type => c.has_type(name),
            };
            let count = self.count(c);
            if let Some(set) = self.entries.get_mut(&c.id) {
                set.retain(|n| has(n));
                if set.len() == count {
                    set.clear();
                }
            }
        }
        let unique: usize = match self.kind {
            Kind::Country => allowed
                .iter()
                .flat_map(|c| c.countries.iter().map(|x| x.name.clone()))
                .collect::<BTreeSet<_>>()
                .len(),
            Kind::Type => allowed
                .iter()
                .flat_map(|c| c.types.iter().map(|x| x.name.clone()))
                .collect::<HashSet<_>>()
                .len(),
        };
        let mut all = self.entries.remove(COMMUNITY_ALL);
        if let Some(set) = all.as_mut() {
            set.retain(|n| allowed.iter().any(|c| self.has(c, n)));
            if set.len() == unique {
                set.clear();
            }
        }
        if let Some(set) = all {
            self.entries.insert(COMMUNITY_ALL.to_string(), set);
        }
    }

    /// `Save`.
    pub fn save_lines(&self) -> Vec<String> {
        let cmd = if self.kind == Kind::Country {
            "add_excluded_country"
        } else {
            "add_excluded_type"
        };
        let mut out = Vec::new();
        for (community, names) in &self.entries {
            for n in names {
                out.push(format!("{cmd} \"{community}\" \"{n}\""));
            }
        }
        out
    }

    pub fn entries(&self) -> &BTreeMap<String, BTreeSet<String>> {
        &self.entries
    }
}
