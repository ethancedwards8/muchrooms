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

#[cfg(test)]
mod test;
mod xmpp;

use crate::error::Error;

use async_trait::async_trait;
use futures::Stream;
use xmpp_parsers::Element;

// Testable interface
#[async_trait]
pub trait ComponentTrait: Stream<Item = Element> + Unpin {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error>;
}

#[cfg(test)]
pub use crate::component::test::Component as TestComponent;
pub use crate::component::xmpp::Component;
