//
// component.rs
// Copyright (C) 2022 Maxime “pep” Buquet <pep@bouah.net>
// Distributed under terms of the GPLv3+ license.
//

use crate::error::Error;

use std::collections::VecDeque;
use std::fmt;
use std::marker::Send;
use std::ops::{Deref, DerefMut};
use std::pin::Pin;
use std::task::Context;

use async_trait::async_trait;
use futures::{task::Poll, Stream};
use log::debug;
use tokio_xmpp::Component as TokioXMPPComponent;
use xmpp_parsers::{iq::Iq, message::Message, presence::Presence, Element};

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

enum Expect {
    Element(TestElement),
    Iq(Box<dyn FnOnce(Iq) + Send + 'static>),
    Presence(Box<dyn FnOnce(Presence) + Send + 'static>),
    Message(Box<dyn FnOnce(Message) + Send + 'static>),
}

impl fmt::Debug for Expect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Expect::")?;
        match self {
            Expect::Element(el) => write!(f, "Element({:?})", String::from(el)),
            Expect::Iq(_) => write!(f, "Iq(<cb>)"),
            Expect::Message(_) => write!(f, "Message(<cb>)"),
            Expect::Presence(_) => write!(f, "Presence(<cb>)"),
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct TestElement(pub Element);

impl Deref for TestElement {
    type Target = Element;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Debug for TestElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", String::from(&self.0))
    }
}

impl fmt::Display for TestElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", String::from(&self.0))
    }
}

impl From<&TestElement> for String {
    fn from(elem: &TestElement) -> Self {
        format!("{}", elem)
    }
}

impl From<Element> for TestElement {
    fn from(elem: Element) -> Self {
        Self(elem)
    }
}

impl From<TestElement> for Element {
    fn from(elem: TestElement) -> Self {
        elem.0
    }
}

impl From<Iq> for TestElement {
    fn from(elem: Iq) -> Self {
        Self(Element::from(elem))
    }
}

impl From<Presence> for TestElement {
    fn from(elem: Presence) -> Self {
        Self(Element::from(elem))
    }
}

impl From<Message> for TestElement {
    fn from(elem: Message) -> Self {
        Self(Element::from(elem))
    }
}

#[derive(Debug)]
pub struct TestComponent {
    in_buffer: VecDeque<TestElement>,
    out_buffer: VecDeque<TestElement>,
    expect_buffer: VecDeque<Expect>,
}

impl TestComponent {
    pub fn new(in_buffer: Vec<Element>) -> Self {
        TestComponent {
            in_buffer: VecDeque::from(
                in_buffer
                    .into_iter()
                    .map(|el| TestElement(el))
                    .collect::<Vec<_>>(),
            ),
            out_buffer: VecDeque::new(),
            expect_buffer: VecDeque::new(),
        }
    }

    /// Adds elements to be expected, in the order they're being added
    pub fn expect<E: Into<TestElement>>(&mut self, el: E) {
        self.expect_buffer.push_back(Expect::Element(el.into()))
    }

    pub fn expect_iq<F: FnOnce(Iq) + Send + 'static>(&mut self, callback: F) {
        self.expect_buffer.push_back(Expect::Iq(Box::new(callback)))
    }

    pub fn expect_message<F: FnOnce(Message) + Send + 'static>(&mut self, callback: F) {
        self.expect_buffer
            .push_back(Expect::Message(Box::new(callback)))
    }

    pub fn expect_presence<F: FnOnce(Presence) + Send + 'static>(&mut self, callback: F) {
        self.expect_buffer
            .push_back(Expect::Presence(Box::new(callback)))
    }

    /// Asserts expected output and actual output are the same
    pub fn assert(&mut self) {
        loop {
            let out = self.out_buffer.pop_front();
            let expected = self.expect_buffer.pop_front();

            match (out, expected) {
                (None, None) => break,
                (Some(out), Some(expected)) => match expected {
                    Expect::Element(el) => assert_eq!(String::from(&el), String::from(&out)),
                    Expect::Iq(cb) => cb(Iq::try_from(out.0).unwrap()),
                    Expect::Message(cb) => cb(Message::try_from(out.0).unwrap()),
                    Expect::Presence(cb) => cb(Presence::try_from(out.0).unwrap()),
                },
                (Some(out), None) => panic!("Missing matching expected element: {:?}", out),
                (None, Some(expected)) => match expected {
                    Expect::Element(el) => panic!("Missing matching sent element: {:?}", el),
                    Expect::Iq(_) => panic!("Missing matching sent iq"),
                    Expect::Message(_) => panic!("Missing matching sent message"),
                    Expect::Presence(_) => panic!("Missing matching sent presence"),
                },
            }
        }
    }

    fn _send_stanza<E: Into<TestElement> + Send>(&mut self, el: E) -> Result<(), Error> {
        Ok(self.out_buffer.push_back(el.into()))
    }
}

impl Stream for TestComponent {
    type Item = Element;

    fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context) -> Poll<Option<Self::Item>> {
        while self.in_buffer.len() > 0 {
            return Poll::Ready(self.in_buffer.pop_front().map(|el| el.0));
        }

        Poll::Ready(None)
    }
}

#[async_trait]
impl ComponentTrait for TestComponent {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
        self._send_stanza(el.into())
    }
}

#[async_trait]
impl ComponentTrait for &mut TestComponent {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
        self._send_stanza(el.into())
    }
}
