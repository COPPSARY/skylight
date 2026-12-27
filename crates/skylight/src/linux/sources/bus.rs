//! The message buses of the user and of the system.

use std::collections::HashMap;
use std::time::Duration;
use zbus::blocking::{connection::Builder, Connection, MessageIterator, Proxy};
use zbus::zvariant::{OwnedValue, Value};

/// A connection whose calls give up, so one stuck program cannot stop others.
pub fn session() -> Option<Connection> {
    Builder::session().ok()?.method_timeout(Duration::from_secs(2)).build().ok()
}

/// The same for what belongs to the computer, such as its battery.
pub fn system() -> Option<Connection> {
    Builder::system().ok()?.method_timeout(Duration::from_secs(2)).build().ok()
}

/// Properties that changed on an object or below it: the object, the
/// interface, and the new values.
pub type Changes = (String, String, HashMap<String, OwnedValue>);

/// Waits for changes at `path` and everything below it.
pub fn changes(bus: &Connection, path: &str) -> Option<impl Iterator<Item = Changes> + use<>> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .ok()?
        .member("PropertiesChanged")
        .ok()?
        .path_namespace(path.to_string())
        .ok()?
        .build();
    let news = MessageIterator::for_match_rule(rule, bus, None).ok()?;
    Some(news.filter_map(|message| {
        let message = message.ok()?;
        let object = message.header().path()?.to_string();
        let (interface, new, _): (String, HashMap<String, OwnedValue>, Vec<String>) = message.body().deserialize().ok()?;
        Some((object, interface, new))
    }))
}

/// Waits for the desktop to say that the screen was locked or went blank, or
/// that it shows something again. All of them use the same word for it.
pub fn blanks(bus: &Connection) -> Option<impl Iterator<Item = bool> + use<>> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .member("ActiveChanged")
        .ok()?
        .build();
    let news = MessageIterator::for_match_rule(rule, bus, None).ok()?;
    Some(news.filter_map(|message| {
        let message = message.ok()?;
        let saver = message.header().interface()?.as_str().ends_with(".ScreenSaver");
        saver.then(|| message.body().deserialize::<bool>().ok())?
    }))
}

/// Looks up properties each time: players do not all announce their changes.
pub fn proxy<'a>(bus: &Connection, service: &'a str, path: &'a str, interface: &'a str) -> Option<Proxy<'a>> {
    zbus::blocking::proxy::Builder::new(bus)
        .destination(service)
        .ok()?
        .path(path)
        .ok()?
        .interface(interface)
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .ok()
}

/// The value inside any variants around it.
fn bare<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(inner) => bare(inner),
        other => other,
    }
}

pub fn text(value: &OwnedValue) -> Option<String> {
    match bare(value) {
        Value::Str(s) => Some(s.to_string()),
        Value::ObjectPath(p) => Some(p.to_string()),
        _ => None,
    }
}

/// Every text of a list, joined.
pub fn list(value: &OwnedValue) -> Option<String> {
    let Value::Array(all) = bare(value) else { return text(value) };
    let all: Vec<_> = all.iter().filter_map(|v| match bare(v) { Value::Str(s) => Some(s.to_string()), _ => None }).collect();
    Some(all.join(", "))
}

pub fn number(value: &OwnedValue) -> Option<i64> {
    match bare(value) {
        Value::U8(n) => Some(*n as i64),
        Value::I16(n) => Some(*n as i64),
        Value::U16(n) => Some(*n as i64),
        Value::I32(n) => Some(*n as i64),
        Value::U32(n) => Some(*n as i64),
        Value::I64(n) => Some(*n),
        Value::U64(n) => Some(*n as i64),
        Value::F64(n) => Some(*n as i64),
        _ => None,
    }
}

pub fn yes(value: &OwnedValue) -> Option<bool> {
    match bare(value) {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}
