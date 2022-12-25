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

use crate::session::Session;

use std::error::Error as StdError;
use std::fmt;

use tokio_xmpp::Error as TokioXMPPError;
use xmpp_parsers::{Error as ParserError, Jid, JidParseError};

#[derive(Debug)]
pub enum Error {
    /// Raised when editing an occupant with a non-matching session JID.
    MismatchJids(Jid, Jid),
    /// Raised when a new occupant tries to use a nickname already assigned in the room.
    NickAlreadyAssigned(String),
    /// Raised when editing or fetching an occupant with a session that isn't associated with the
    /// occupant.
    NonexistantSession(Session),
    SessionAlreadyExists(Session),
    /// Raised when fetching an occupant with a nickname that isn't assigned in the room.
    ParticipantNotFound(String),
    /// Raised whenever an operation is applied to a session which isn't the primary session, used
    /// for Multi-Session Nick support.
    SecondarySession(Session),
    /// The origin (from) JID isn't of the expected for (bare or full)
    InvalidOriginJid,
    /// The destination (to) JID isn't of the expected for (bare or full)
    InvalidDestinationJid,
    /// Unhandled Iq with error description
    UnhandledIq(String),
    /// Jid Parse errors
    Jid(Box<JidParseError>),
    /// TokioXMPP errors
    Xmpp(Box<TokioXMPPError>),
    /// Parser errors
    Parser(Box<ParserError>),
}

impl StdError for Error {}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::MismatchJids(jid1, jid2) => write!(f, "Mismatch Jids: {}, {}", jid1, jid2),
            Error::NickAlreadyAssigned(err) => write!(f, "Nickname already assigned: {}", err),
            Error::NonexistantSession(err) => write!(f, "Session doesn't exist: {:?}", err),
            Error::SessionAlreadyExists(err) => write!(f, "Session already exist: {:?}", err),
            Error::ParticipantNotFound(err) => write!(f, "Participant not found: {}", err),
            Error::SecondarySession(err) => write!(f, "Secondary session: {:?}", err),
            Error::InvalidOriginJid => write!(f, "Invalid origin JID"),
            Error::InvalidDestinationJid => write!(f, "Invalid destination JID"),
            Error::UnhandledIq(err) => write!(f, "Unhandled Iq: {:?}", err),
            Error::Jid(err) => write!(f, "Jid Parse error: {}", err),
            Error::Xmpp(err) => write!(f, "XMPP error: {}", err),
            Error::Parser(err) => write!(f, "Parser error: {}", err),
        }
    }
}

impl From<JidParseError> for Error {
    fn from(err: JidParseError) -> Error {
        Error::Jid(Box::new(err))
    }
}

impl From<TokioXMPPError> for Error {
    fn from(err: TokioXMPPError) -> Error {
        Error::Xmpp(Box::new(err))
    }
}

impl From<ParserError> for Error {
    fn from(err: ParserError) -> Error {
        Error::Parser(Box::new(err))
    }
}
