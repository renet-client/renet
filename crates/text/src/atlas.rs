//! `CAtlas`: the rectangle packer that places glyphs in the atlas textures.

use std::collections::HashMap;

/// Sections with a smaller width or height are not created when cutting
/// larger sections, to avoid collecting many small unusable ones.
const MIN_SECTION_DIMENSION: usize = 6;

/// Sections with both dimensions up to this are kept in the per-size map,
/// larger ones in the list.
const MAX_SECTION_DIMENSION_MAPPED: usize = 8 * MIN_SECTION_DIMENSION;

#[derive(Clone, Copy, Debug)]
struct Section {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Atlas {
    texture_dimension: usize,
    sections: Vec<Section>,
    sections_map: HashMap<(usize, usize), Vec<Section>>,
}

impl Atlas {
    fn add_section(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let section = Section { x, y, w, h };
        if w <= MAX_SECTION_DIMENSION_MAPPED && h <= MAX_SECTION_DIMENSION_MAPPED {
            self.sections_map.entry((w, h)).or_default().push(section);
        } else {
            self.sections.push(section);
        }
    }

    /// Places a `width` x `height` rectangle at the top-left of `section` and
    /// keeps the usable rest of it.
    fn use_section(&mut self, s: Section, width: usize, height: usize) -> (i32, i32) {
        let pos = (s.x as i32, s.y as i32);
        let cut_w = s.w - width;
        let cut_h = s.h - height;
        if cut_w == 0 {
            if cut_h >= MIN_SECTION_DIMENSION {
                self.add_section(s.x, s.y + height, s.w, cut_h);
            }
        } else if cut_h == 0 {
            if cut_w >= MIN_SECTION_DIMENSION {
                self.add_section(s.x + width, s.y, cut_w, s.h);
            }
        } else if cut_w > cut_h {
            if cut_w >= MIN_SECTION_DIMENSION {
                self.add_section(s.x + width, s.y, cut_w, s.h);
            }
            if cut_h >= MIN_SECTION_DIMENSION {
                self.add_section(s.x, s.y + height, width, cut_h);
            }
        } else {
            if cut_h >= MIN_SECTION_DIMENSION {
                self.add_section(s.x, s.y + height, s.w, cut_h);
            }
            if cut_w >= MIN_SECTION_DIMENSION {
                self.add_section(s.x + width, s.y, cut_w, height);
            }
        }
        pos
    }

    /// `Clear`: one free section covering the whole texture.
    pub(crate) fn clear(&mut self, texture_dimension: usize) {
        self.texture_dimension = texture_dimension;
        self.sections.clear();
        self.sections.push(Section {
            x: 0,
            y: 0,
            w: texture_dimension,
            h: texture_dimension,
        });
        self.sections_map.clear();
    }

    /// `IncreaseDimension`: covers the new area with three squares, put at
    /// the front of the list so they are considered last.
    pub(crate) fn increase_dimension(&mut self, new_texture_dimension: usize) {
        assert!(
            new_texture_dimension == self.texture_dimension * 2,
            "New atlas dimension must be twice the old one"
        );
        let d = self.texture_dimension;
        self.sections.push(Section {
            x: d,
            y: d,
            w: d,
            h: d,
        });
        self.sections.push(Section {
            x: d,
            y: 0,
            w: d,
            h: d,
        });
        self.sections.push(Section {
            x: 0,
            y: d,
            w: d,
            h: d,
        });
        self.sections.rotate_right(3);
        self.texture_dimension = new_texture_dimension;
    }

    /// `Add`: the position of a free `width` x `height` rectangle, if any.
    pub(crate) fn add(&mut self, width: usize, height: usize) -> Option<(i32, i32)> {
        if self.sections.is_empty()
            || self.texture_dimension < width
            || self.texture_dimension < height
        {
            return None;
        }

        // small sections: exact size first, then wider, then taller
        if width <= MAX_SECTION_DIMENSION_MAPPED && height <= MAX_SECTION_DIMENSION_MAPPED {
            let candidates = std::iter::once((width, height))
                .chain((width + 1..=MAX_SECTION_DIMENSION_MAPPED).map(|w| (w, height)))
                .chain((height + 1..=MAX_SECTION_DIMENSION_MAPPED).map(|h| (width, h)));
            for key in candidates {
                if let Some(section) = self.sections_map.get_mut(&key).and_then(Vec::pop) {
                    return Some(self.use_section(section, width, height));
                }
            }
        }

        // the large section with the smallest loss, searched from the back
        let mut smallest_loss = usize::MAX;
        let mut smallest_index = None;
        for (index, s) in self.sections.iter().enumerate().rev() {
            if s.w < width || s.h < height {
                continue;
            }
            let loss_w = s.w - width;
            let loss_h = s.h - height;
            let loss = if loss_w == 0 {
                loss_h
            } else if loss_h == 0 {
                loss_w
            } else {
                loss_w.wrapping_mul(loss_h)
            };
            if loss < smallest_loss {
                smallest_loss = loss;
                smallest_index = Some(index);
                if smallest_loss == 0 {
                    break;
                }
            }
        }
        let section = self.sections.remove(smallest_index?);
        Some(self.use_section(section, width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_and_grows() {
        let mut a = Atlas::default();
        a.clear(64);
        assert_eq!(a.add(64, 64), Some((0, 0)));
        assert_eq!(a.add(1, 1), None);
        a.increase_dimension(128);
        // the three new squares are considered last, so the bottom-left one
        // (pushed last, rotated to the back) is found first from the back
        assert_eq!(a.add(64, 64), Some((0, 64)));
        assert_eq!(a.add(10, 10), Some((64, 0)));
        assert_eq!(a.add(200, 1), None);
    }
}
