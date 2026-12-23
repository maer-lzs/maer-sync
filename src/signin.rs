// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! A sign-in or a change of password, cut where the expensive part begins.
//!
//! Checking a credential takes a tenth of a second and 32 MiB on purpose. The
//! store hands out everything that needs (`Store::sign_in_check`), the work
//! happens on its own (`Check::derive`), and the store takes the result back
//! (`Store::sign_in_finish`). In between nothing holds the store.

use crate::authorization as az;

/// What the caller offers as the current credential.
pub enum Offer {
    Proof(Vec<u8>),
    Secret(String),
}

/// What a change of password sets. The caller has checked the lengths.
pub struct NewPassword {
    pub salt: Vec<u8>,
    pub rounds: u64,
    pub proof: Vec<u8>,
}

/// The row of an account as it was read for the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub secret: String,
    pub form: String,
    pub operator: bool,
}

/// Everything the derivation needs, owned, so it can go to another thread.
pub struct Check {
    pub(crate) owner: String,
    pub(crate) device: String,
    pub(crate) offer: Offer,
    pub(crate) change: Option<NewPassword>,
    pub(crate) row: Option<Row>,
    /// The stored form to compare with: the one of the account, or the decoy.
    /// None where the offer must not be touched; the time is spent anyway.
    pub(crate) against: Option<String>,
    /// The stored form of this account cannot be read, so nothing fits it.
    pub unreadable: bool,
    /// Whether a match counts. It never does against the decoy.
    pub(crate) counts: bool,
}

pub struct Checked {
    pub(crate) check: Check,
    pub(crate) fits: bool,
    /// The stored form of the new password, only made when the offer fits.
    pub(crate) stored_new: Option<Result<String, String>>,
}

impl Check {
    /// One derivation, whatever the account and the offer look like: the
    /// duration of a refusal must not tell the cases apart. Only an accepted
    /// change takes a second one, for the form of the new password.
    pub fn derive(self) -> Checked {
        let same = match (&self.against, &self.offer) {
            (Some(stored), Offer::Proof(p)) => az::proof_matches(stored, p),
            (Some(stored), Offer::Secret(s)) => az::secret_matches(stored, s),
            (None, _) => { az::zeit_verbrauchen(); false }
        };
        let fits = same && self.counts;
        let stored_new = match &self.change {
            Some(new) if fits => Some(az::zufall(az::SALT_BYTES)
                .and_then(|salt| az::hash_proof(&new.proof, &salt))),
            _ => None,
        };
        Checked { check: self, fits, stored_new }
    }
}
