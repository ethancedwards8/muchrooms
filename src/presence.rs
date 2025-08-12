// Copyright (C) 2022-2099 The crate authors.
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU Affero General Public License as published by the
// Free Software Foundation, either version 3 of the License, or (at your
// option) any later version.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero General Public License
// for more details.
//
// You should have received a copy of the GNU Affero General Public License
// along with this program. If not, see <https://www.gnu.org/licenses/>.

use crate::error::Error;
use std::convert::TryFrom;
use std::ops::{Deref, DerefMut};
use tokio_xmpp::{jid::Jid, parsers::presence::Presence};

/// Presence that has a FullJid as destination (to).
#[derive(Debug, Clone, PartialEq)]
pub struct PresenceFull(Presence);

impl TryFrom<Presence> for PresenceFull {
	type Error = Error;

	fn try_from(presence: Presence) -> Result<Self, Self::Error> {
		let (from, to) = (
			presence.from.as_ref().map(Jid::try_as_full),
			presence.to.as_ref().map(Jid::try_as_full),
		);
		match (from, to) {
			(Some(Ok(_)), Some(Ok(_))) => (),
			(Some(Ok(_)), _) => return Err(Error::InvalidDestinationJid),
			(_, Some(Ok(_))) => return Err(Error::InvalidOriginJid),
			_ => return Err(Error::InvalidOriginJid),
		}

		Ok(Self(presence))
	}
}

impl Deref for PresenceFull {
	type Target = Presence;

	fn deref(&self) -> &Self::Target {
		&self.0
	}
}

impl DerefMut for PresenceFull {
	fn deref_mut(&mut self) -> &mut Self::Target {
		&mut self.0
	}
}
