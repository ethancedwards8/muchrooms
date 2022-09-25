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

#[cfg(test)]
use std::collections::VecDeque;
#[cfg(test)]
use std::fmt;
use std::marker::Send;
use std::ops::{Deref, DerefMut};
use std::pin::Pin;
use std::task::Context;
#[cfg(test)]
use std::thread;

use async_trait::async_trait;
use futures::{task::Poll, Stream};
use log::debug;
use tokio_xmpp::Component as TokioXMPPComponent;
use xmpp_parsers::Element;
#[cfg(test)]
use xmpp_parsers::{iq::Iq, message::Message, presence::Presence};

// Testable interface
#[async_trait]
pub trait ComponentTrait: Stream<Item = Element> + Unpin {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error>;
}

pub struct Component(TokioXMPPComponent);

impl Stream for Component {
    type Item = Element;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.0).poll_next(cx)
    }
}

#[async_trait]
impl ComponentTrait for Component {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
        let el: Element = el.into();
        debug!("SEND: {}", String::from(&el));
        self.0.send_stanza(el).await?;
        Ok(())
    }
}

#[async_trait]
impl ComponentTrait for &mut Component {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
        let el: Element = el.into();
        debug!("SEND: {}", String::from(&el));
        self.0.send_stanza(el).await?;
        Ok(())
    }
}

impl Deref for Component {
    type Target = TokioXMPPComponent;

    fn deref(&self) -> &TokioXMPPComponent {
        &self.0
    }
}

impl DerefMut for Component {
    fn deref_mut(&mut self) -> &mut TokioXMPPComponent {
        &mut self.0
    }
}

impl Component {
    pub async fn new(jid: &str, password: &str, server: &str, port: u16) -> Result<Self, Error> {
        Ok(Component(
            TokioXMPPComponent::new(jid, password, server, port).await?,
        ))
    }
}

#[cfg(test)]
enum Expect {
    /// Simple Element
    Element(TestElement),
    /// Callback taking an Iq, with a description alongside
    Iq(Box<dyn FnOnce(Iq) + Send + 'static>, String),
    /// Callback taking a Presence, with a description alongside
    Presence(Box<dyn FnOnce(Presence) + Send + 'static>, String),
    /// Callback taking a Message, with a description alongside
    Message(Box<dyn FnOnce(Message) + Send + 'static>, String),
}

#[cfg(test)]
impl fmt::Debug for Expect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Expect::")?;
        match self {
            Expect::Element(el) => write!(f, "Element({:?})", String::from(el)),
            Expect::Iq(_, desc) => write!(f, "Iq(<cb>, {})", desc),
            Expect::Message(_, desc) => write!(f, "Message(<cb>, {})", desc),
            Expect::Presence(_, desc) => write!(f, "Presence(<cb>, {})", desc),
        }
    }
}

#[cfg(test)]
#[derive(Clone, Eq, PartialEq)]
pub struct TestElement(pub Element);

#[cfg(test)]
impl Deref for TestElement {
    type Target = Element;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(test)]
impl fmt::Debug for TestElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", String::from(&self.0))
    }
}

#[cfg(test)]
impl fmt::Display for TestElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", String::from(&self.0))
    }
}

#[cfg(test)]
impl From<&TestElement> for String {
    fn from(elem: &TestElement) -> Self {
        format!("{}", elem)
    }
}

#[cfg(test)]
impl From<Element> for TestElement {
    fn from(elem: Element) -> Self {
        Self(elem)
    }
}

#[cfg(test)]
impl From<TestElement> for Element {
    fn from(elem: TestElement) -> Self {
        elem.0
    }
}

#[cfg(test)]
impl From<Iq> for TestElement {
    fn from(elem: Iq) -> Self {
        Self(Element::from(elem))
    }
}

#[cfg(test)]
impl From<Presence> for TestElement {
    fn from(elem: Presence) -> Self {
        Self(Element::from(elem))
    }
}

#[cfg(test)]
impl From<Message> for TestElement {
    fn from(elem: Message) -> Self {
        Self(Element::from(elem))
    }
}

#[cfg(test)]
#[derive(Debug)]
pub struct TestComponent {
    in_buffer: VecDeque<TestElement>,
    expect_buffer: VecDeque<Expect>,
}

#[cfg(test)]
impl TestComponent {
    pub fn new(in_buffer: Vec<Element>) -> Self {
        TestComponent {
            in_buffer: VecDeque::from(
                in_buffer
                    .into_iter()
                    .map(|el| TestElement(el))
                    .collect::<Vec<_>>(),
            ),
            expect_buffer: VecDeque::new(),
        }
    }

    /// Adds elements to be expected, in the order they're being added
    pub fn expect<E: Into<TestElement>>(&mut self, el: E) {
        self.expect_buffer.push_back(Expect::Element(el.into()))
    }

    pub fn expect_iq<F: FnOnce(Iq) + Send + 'static, S: Into<String>>(
        &mut self,
        callback: F,
        desc: S,
    ) {
        self.expect_buffer
            .push_back(Expect::Iq(Box::new(callback), desc.into()))
    }

    pub fn expect_message<F: FnOnce(Message) + Send + 'static, S: Into<String>>(
        &mut self,
        callback: F,
        desc: S,
    ) {
        self.expect_buffer
            .push_back(Expect::Message(Box::new(callback), desc.into()))
    }

    pub fn expect_presence<F: FnOnce(Presence) + Send + 'static, S: Into<String>>(
        &mut self,
        callback: F,
        desc: S,
    ) {
        self.expect_buffer
            .push_back(Expect::Presence(Box::new(callback), desc.into()))
    }

    fn send_stanza_inner<E: Into<TestElement> + Send>(&mut self, el: E) -> Result<(), Error> {
        let out: TestElement = el.into();
        let expected = self.expect_buffer.pop_front();

        match expected {
            Some(expected) => match expected {
                Expect::Element(el) => assert_eq!(String::from(&el), String::from(&out)),
                Expect::Iq(cb, _) => match Iq::try_from(out.0.clone()) {
                    Ok(iq) => cb(iq),
                    _ => panic!(
                        "Mismatch stanza type. Expected iq, got: {}",
                        String::from(&out)
                    ),
                },
                Expect::Message(cb, _) => match Message::try_from(out.0.clone()) {
                    Ok(message) => cb(message),
                    _ => panic!(
                        "Mismatch stanza type. Expected message, got: {}",
                        String::from(&out)
                    ),
                },
                Expect::Presence(cb, _) => match Presence::try_from(out.0.clone()) {
                    Ok(presence) => cb(presence),
                    _ => panic!(
                        "Mismatch stanza type. Expected presence, got: {}",
                        String::from(&out)
                    ),
                },
            },
            None => panic!("Missing matching expected element: {:?}", out),
        }

        Ok(())
    }
}

#[cfg(test)]
impl Stream for TestComponent {
    type Item = Element;

    fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context) -> Poll<Option<Self::Item>> {
        while self.in_buffer.len() > 0 {
            return Poll::Ready(self.in_buffer.pop_front().map(|el| el.0));
        }

        Poll::Ready(None)
    }
}

#[cfg(test)]
impl Drop for TestComponent {
    fn drop(&mut self) {
        // Don't assert if we're already panicking. Rustc displays a huge backtrace when "panicked
        // while panicking" even when nobody asks for it (RUST_BACKTRACE unset). Let the error
        // appear if there isn't any other error.
        if !thread::panicking() {
            assert!(
                self.expect_buffer.is_empty(),
                "Remaining expected elements in the buffer"
            );
        }
    }
}

#[cfg(test)]
#[async_trait]
impl ComponentTrait for TestComponent {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
        self.send_stanza_inner(el.into())
    }
}

#[cfg(test)]
#[async_trait]
impl ComponentTrait for &mut TestComponent {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
        self.send_stanza_inner(el.into())
    }
}
