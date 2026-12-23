// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The way of a witness to the real network, in one place: only a run by
//! hand with `MAER_PROBELAUF=1` set gets it. Without the variable the run is
//! red and says what is missing; ending green it would claim a measurement
//! that was never made.

use maer_sync_abruf::netz::{Netz, SystemUhr};
use maer_sync_abruf::ureq_holer::UreqHoler;

/// The net of the program, for `MAER_PROBELAUF` as the environment has it.
pub fn real_net(variable: Option<&str>) -> Result<Netz<UreqHoler, SystemUhr>, String> {
    if variable != Some("1") {
        return Err("this run asks the real sources and needs MAER_PROBELAUF=1; nothing was fetched".into());
    }
    Ok(Netz::new(UreqHoler::new(), SystemUhr))
}

/// The same with the variable of this process; red without it.
#[allow(dead_code)]
pub fn real_net_or_red() -> Netz<UreqHoler, SystemUhr> {
    real_net(std::env::var("MAER_PROBELAUF").ok().as_deref()).unwrap_or_else(|e| panic!("{e}"))
}
