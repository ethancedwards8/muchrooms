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

use std::error::Error as StdError;
use std::fmt;

use tokio_xmpp::Error as TokioXMPPError;
use xmpp_parsers::{Error as ParserError, FullJid, Jid};

#[derive(Debug)]
pub enum Error {
    MismatchJids(Jid, Jid),
    NickAlreadyAssigned(String),
    NonexistantSession(FullJid),
    SessionAlreadyExists(FullJid),
    XMPPError(TokioXMPPError),
    ParserError(ParserError),
}

impl StdError for Error {}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::MismatchJids(jid1, jid2) => write!(f, "Mismatch Jids: {}, {}", jid1, jid2),
            Error::NickAlreadyAssigned(err) => write!(f, "Nickname already assigned: {}", err),
            Error::NonexistantSession(err) => write!(f, "Session doesn't exist: {}", err),
            Error::SessionAlreadyExists(err) => write!(f, "Session already exist: {}", err),
            Error::XMPPError(err) => write!(f, "XMPP error: {}", err),
            Error::ParserError(err) => write!(f, "Parser error: {}", err),
        }
    }
}

impl From<TokioXMPPError> for Error {
    fn from(err: TokioXMPPError) -> Error {
        Error::XMPPError(err)
    }
}

impl From<ParserError> for Error {
    fn from(err: ParserError) -> Error {
        Error::ParserError(err)
    }
}
