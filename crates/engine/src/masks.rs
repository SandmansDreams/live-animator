//! Mask layers. The layers right under one only show where it has artwork.
//!
//! What a mask covers is always the unbroken run of masked layers right under it, so there's nothing
//! to keep in step when layers move around. Every command leaves it that way.

use crate::command::{GONE, Refused};
use crate::project::{Layer, Timeline};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::Arc;

/// What a layer has to do with masks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Masking {
    #[default]
    None,
    /// Isn't seen itself. The masked layers right under it only show where it has artwork, and are
    /// see-through where that is.
    Mask,
    /// Only shows where the mask above it lets it.
    Masked,
}

impl Masking {
    pub(crate) fn is_none(&self) -> bool {
        *self == Masking::None
    }
}

impl Timeline {
    /// The mask layer above a masked layer.
    pub fn mask_of(&self, n: usize) -> Option<usize> {
        if self.layers.get(n)?.masking != Masking::Masked {
            return None;
        }
        let above = self.layers[..n].iter().rposition(|l| l.masking != Masking::Masked)?;
        (self.layers[above].masking == Masking::Mask).then_some(above)
    }
    /// The layers that a mask layer masks. Empty for any other.
    pub fn masked_by(&self, n: usize) -> Range<usize> {
        if self.layers.get(n).is_none_or(|l| l.masking != Masking::Mask) {
            return n..n;
        }
        n + 1..n + 1 + self.layers[n + 1..].iter().take_while(|l| l.masking == Masking::Masked).count()
    }
}

fn set(t: &mut Timeline, n: usize, to: Masking) {
    if t.layers[n].masking != to {
        Arc::make_mut(&mut t.layers[n]).masking = to;
    }
}

/// Whether a layer that goes in at `n` is masked, going by the ones that end up on either side.
pub(crate) fn joins(t: &Timeline, n: usize) -> bool {
    let is = |n: Option<usize>, what: Masking| n.and_then(|n| t.layers.get(n)).is_some_and(|l| l.masking == what);
    is(n.checked_sub(1), Masking::Mask) || is(Some(n), Masking::Masked)
}

/// Puts right what a change to the layers left: ones that ended up in between masked layers are
/// masked too, and there are none without a mask.
pub fn tidy(t: &mut Timeline) {
    if t.layers.iter().all(|l| l.masking.is_none()) {
        return;
    }
    for n in 0..t.layers.len() {
        let under = n > 0 && !t.layers[n - 1].masking.is_none();
        match t.layers[n].masking {
            Masking::Masked if !under => set(t, n, Masking::None),
            Masking::None if under && t.layers[n + 1..].iter().take_while(|l| l.masking != Masking::Mask).any(|l| l.masking == Masking::Masked) => set(t, n, Masking::Masked),
            _ => {}
        }
    }
}

pub(crate) fn change(t: &mut Timeline, n: usize, to: Masking) -> Result<(), Refused> {
    match to {
        Masking::Mask => {
            if t.layers.get(n + 1).is_none_or(|l| l.masking == Masking::Mask) {
                return Err(Refused("There's no layer under this one for it to mask."));
            }
            set(t, n, to);
            Arc::make_mut(&mut t.layers[n]).guide = false;
            set(t, n + 1, Masking::Masked);
        }
        Masking::Masked => {
            if n == 0 || t.layers[n - 1].masking.is_none() {
                return Err(Refused("Drag it right under a mask layer first."));
            }
            set(t, n, to);
        }
        Masking::None => match t.mask_of(n) {
            Some(mask) => {
                // From the middle, it goes to just under the rest.
                let end = t.masked_by(mask).end;
                t.layers[n..end].rotate_left(1);
                set(t, end - 1, to);
            }
            None => (n..t.masked_by(n).end.max(n + 1)).for_each(|n| set(t, n, to)),
        },
    }
    Ok(())
}

/// Adds a mask layer over a layer.
pub(crate) fn add(t: &mut Timeline, n: usize, name: String) -> Result<Arc<Layer>, Refused> {
    match t.layers.get(n).ok_or(GONE)?.masking {
        Masking::None => {}
        Masking::Mask => return Err(Refused("This layer is a mask already.")),
        Masking::Masked => return Err(Refused("This layer has a mask already.")),
    }
    let new = Arc::new(Layer { masking: Masking::Mask, ..Layer::new(name) });
    t.layers.insert(n, new.clone());
    set(t, n + 1, Masking::Masked);
    Ok(new)
}

/// Takes a layer out. Without its mask, a masked layer is like any other.
pub(crate) fn remove(t: &mut Timeline, n: usize) {
    for n in t.masked_by(n) {
        set(t, n, Masking::None);
    }
    t.layers.remove(n);
}

/// Moves a layer to a place in the finished list. A mask takes what it masks along.
pub(crate) fn move_layer(t: &mut Timeline, n: usize, to: usize) {
    let is_mask = t.layers[n].masking == Masking::Mask;
    let mut moved: Vec<Arc<Layer>> = t.layers.drain(n..t.masked_by(n).end.max(n + 1)).collect();
    let mut at = to.min(t.layers.len());
    if is_mask {
        // Not in between the ones another mask has.
        if let Some(other) = t.mask_of(at) {
            let end = t.masked_by(other).end;
            at = if at - other <= end - at { other } else { end };
        }
    } else {
        let was = moved[0].masking == Masking::Masked;
        let stays = was && at > 0 && t.layers[at - 1].masking == Masking::Masked;
        let now = if stays || joins(t, at) { Masking::Masked } else { Masking::None };
        if moved[0].masking != now {
            Arc::make_mut(&mut moved[0]).masking = now;
        }
    }
    t.layers.splice(at..at, moved);
}
