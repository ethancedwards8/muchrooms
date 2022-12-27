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

use crate::occupant::Occupant;
use crate::presence::PresenceFull;
use crate::room::Room;
use crate::session::Nick;
use std::str::FromStr;
use std::sync::LazyLock;
use xmpp_parsers::{
    presence::{Presence, Type as PresenceType},
    BareJid, FullJid,
};

pub const COMPONENT_JID: LazyLock<BareJid> =
    LazyLock::new(|| BareJid::from_str("commons.social").unwrap());
pub const ROOM1_BARE: LazyLock<BareJid> =
    LazyLock::new(|| COMPONENT_JID.clone().with_node("direct-action"));

/// https://en.wikipedia.org/wiki/Louise_Michel
pub const LOUISE_BARE: LazyLock<BareJid> =
    LazyLock::new(|| BareJid::from_str("louise@example.net").unwrap());
pub const LOUISE_FULL1: LazyLock<FullJid> =
    LazyLock::new(|| LOUISE_BARE.clone().with_resource("commune"));
pub const LOUISE_FULL2: LazyLock<FullJid> =
    LazyLock::new(|| LOUISE_BARE.clone().with_resource("desktop"));
pub const LOUISE_NICK: &'static str = "louise";
pub const LOUISE_ROOM1_PART: LazyLock<FullJid> =
    LazyLock::new(|| ROOM1_BARE.clone().with_resource(LOUISE_NICK));

/// https://en.wikipedia.org/wiki/Kanno_Sugako
pub const SUGAKO_BARE: LazyLock<BareJid> =
    LazyLock::new(|| BareJid::from_str("すがこ@example.net").unwrap());
pub const SUGAKO_FULL1: LazyLock<FullJid> =
    LazyLock::new(|| SUGAKO_BARE.clone().with_resource("desktop"));
pub const SUGAKO_FULL2: LazyLock<FullJid> =
    LazyLock::new(|| SUGAKO_BARE.clone().with_resource("mobile"));
pub const SUGAKO_NICK: &'static str = "すがこ";
pub const SUGAKO_ROOM1_PART: LazyLock<FullJid> =
    LazyLock::new(|| ROOM1_BARE.clone().with_resource(SUGAKO_NICK));

/// https://en.wikipedia.org/wiki/Rosa_Luxemburg
pub const ROSA_BARE: LazyLock<BareJid> =
    LazyLock::new(|| BareJid::from_str("rosa@example.net").unwrap());
pub const ROSA_FULL1: LazyLock<FullJid> =
    LazyLock::new(|| ROSA_BARE.clone().with_resource("desktop"));
pub const ROSA_FULL2: LazyLock<FullJid> =
    LazyLock::new(|| ROSA_BARE.clone().with_resource("mobile"));
pub const ROSA_NICK: &'static str = "rosa";
pub const ROSA_ROOM1_PART: LazyLock<FullJid> =
    LazyLock::new(|| ROOM1_BARE.clone().with_resource(ROSA_NICK));

/// https://en.wikipedia.org/wiki/Peter_Kropotkin
pub const PETER_BARE: LazyLock<BareJid> =
    LazyLock::new(|| BareJid::from_str("peter@example.net").unwrap());
pub const PETER_FULL1: LazyLock<FullJid> =
    LazyLock::new(|| PETER_BARE.clone().with_resource("desktop"));
pub const PETER_FULL2: LazyLock<FullJid> =
    LazyLock::new(|| PETER_BARE.clone().with_resource("mobile"));
pub const PETER_NICK: &'static str = "peter";
pub const PETER_ROOM1_PART: LazyLock<FullJid> =
    LazyLock::new(|| ROOM1_BARE.clone().with_resource(PETER_NICK));

pub fn one_participant_room(roomjid: BareJid) -> Room {
    let mut room = Room::new(roomjid.clone());
    let presence_louise = Presence::new(PresenceType::None)
        .with_from(LOUISE_FULL1.clone())
        .with_to(LOUISE_ROOM1_PART.clone());
    room.occupants.insert(
        String::from(LOUISE_NICK),
        Occupant::new(PresenceFull::try_from(presence_louise).unwrap()).unwrap(),
    );
    room
}

pub fn two_participant_room(roomjid: BareJid) -> Room {
    let mut room = Room::new(roomjid.clone());
    let presence_louise = Presence::new(PresenceType::None)
        .with_from(LOUISE_FULL1.clone())
        .with_to(LOUISE_ROOM1_PART.clone());
    let presence_sugako = Presence::new(PresenceType::None)
        .with_from(SUGAKO_FULL1.clone())
        .with_to(SUGAKO_ROOM1_PART.clone());
    room.occupants.insert(
        String::from(LOUISE_NICK),
        Occupant::new(PresenceFull::try_from(presence_louise).unwrap()).unwrap(),
    );
    room.occupants.insert(
        String::from(SUGAKO_NICK),
        Occupant::new(PresenceFull::try_from(presence_sugako).unwrap()).unwrap(),
    );
    room
}

// TODO: Fix this. Add yet another layer of struct that doesn't send stanzas so we don't need to
// duplicate Room code in here without all the safeguards?
pub async fn new_room<N: Into<Nick>>(roomjid: BareJid, occupants: Vec<(N, Vec<FullJid>)>) -> Room {
    let mut room = Room::new(roomjid.clone());
    for (nick, occupant) in occupants {
        let nick: Nick = nick.into();
        let participant = roomjid.clone().with_resource(nick.clone());

        for session in occupant {
            let presence = PresenceFull::try_from(
                Presence::new(PresenceType::None)
                    .with_to(participant.clone())
                    .with_from(session),
            )
            .unwrap();

            match room.occupants.get_mut(&nick) {
                Some(occupant) => occupant.add_session(presence).unwrap(),
                None => {
                    let _ = room
                        .occupants
                        .insert(nick.clone(), Occupant::new(presence).unwrap());
                }
            };
        }
    }
    room
}
