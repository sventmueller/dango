//! The shape of what is serialised: the fields of every struct, those left out included, with what a reader takes in
//! them, and the variants of every enum.

use std::collections::{BTreeMap, BTreeSet};

use ide_core::json::LARGEST_NUMBER;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize, ser};
use serde_json::{Error, Value};

use crate::enums::INSIDE;

/// The fields or variants by the name of their type.
pub(crate) type Shape = BTreeMap<String, BTreeMap<String, Form>>;

/// What a reader takes in a field; nothing for a variant.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Form {
    /// Whether what holds the field cannot be read without it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) required: bool,
    /// The types of its values, null left out.
    #[serde(default, rename = "type", skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) kinds: BTreeSet<String>,
    /// The largest number it takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) largest: Option<u64>,
}

/// A field or variant where it stands in a value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Note {
    /// The pointer to what holds it.
    place: String,
    /// The type it belongs to.
    of: String,
    name: String,
    is_field: bool,
}

/// What reads a changed value again and writes it as it was understood; `None` where it cannot be read.
pub(crate) type Reread<'a> = &'a dyn Fn(&Value) -> Option<Value>;

/// What serde calls JSON that is passed on as it is.
const RAW: &str = "$serde_json::private::RawValue";

/// The shape of `value`.
pub(crate) fn of<T: Serialize + DeserializeOwned>(value: &T) -> Shape {
    let written = serde_json::to_value(value).unwrap();
    forms(&noted(value), &written, &|json| {
        let again: T = serde_json::from_value(json.clone()).ok()?;
        serde_json::to_value(&again).ok()
    })
}

fn noted<T: Serialize>(value: &T) -> Vec<Note> {
    let mut notes = Vec::new();
    let trace = Trace {
        notes: &mut notes,
        place: String::new(),
        at: 0,
        key: String::new(),
    };
    value.serialize(trace).unwrap();
    notes
}

/// What `reread` takes at each of `notes` in `json`.
fn forms(notes: &[Note], json: &Value, reread: Reread) -> Shape {
    let mut shape = Shape::new();
    for note in notes {
        let held = json.pointer(&note.place).and_then(|holder| holder.get(&note.name));
        let form = match held {
            Some(held) if note.is_field && !held.is_null() => form(note, held, json, reread),
            _ => Form::default(),
        };
        join(
            &mut shape,
            Shape::from([(note.of.clone(), BTreeMap::from([(note.name.clone(), form)]))]),
        );
    }
    shape
}

fn form(note: &Note, held: &Value, json: &Value, reread: Reread) -> Form {
    let changed = |with: Option<Value>| -> Option<Value> {
        let mut json = json.clone();
        let holder = json.pointer_mut(&note.place)?.as_object_mut()?;
        match with {
            Some(value) => holder.insert(note.name.clone(), value),
            None => holder.remove(&note.name),
        };
        reread(&json)?.pointer(&note.place).cloned()
    };
    let others = |holder: &Value| -> Option<serde_json::Map<String, Value>> {
        let mut fields = holder.as_object()?.clone();
        fields.remove(&note.name);
        Some(fields)
    };
    let was = json.pointer(&note.place).and_then(others);
    let is_read_without = changed(None).is_some_and(|holder| others(&holder) == was);
    let takes = |number: &u64| {
        changed(Some(Value::from(*number)))
            .and_then(|holder| holder.get(&note.name)?.as_f64())
            .is_some_and(|read| read == *number as f64)
    };
    let sizes = [u32::MAX.into(), i32::MAX as u64, u16::MAX.into(), u8::MAX.into()];
    Form {
        required: !is_read_without,
        kinds: BTreeSet::from([kind(held)]),
        largest: (held.is_number())
            .then(|| [LARGEST_NUMBER].into_iter().chain(sizes).find(takes))
            .flatten(),
    }
}

/// The type of `value` as JSON Schema names it, a list with that of its entries.
fn kind(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(_) => "boolean".to_owned(),
        Value::Number(number) if number.is_f64() => "number".to_owned(),
        Value::Number(_) => "integer".to_owned(),
        Value::String(_) => "string".to_owned(),
        Value::Array(entries) => match entries.first() {
            Some(first) => format!("array of {}", kind(first)),
            None => "array".to_owned(),
        },
        Value::Object(_) => "object".to_owned(),
    }
}

/// What keeps fields it does not know, which serde writes as a map without a name: the method of the message, or none
/// for all, the place in it and the name for `shape.json`.
const OPEN: [(&str, &str, &str); 5] = [
    ("connection/hello", "/params", "Hello"),
    ("connection/hello", "/params/limits", "Hello.limits"),
    ("connection/hello", "/result", "Welcome"),
    ("connection/hello", "/result/limits", "Welcome.limits"),
    ("", "/error/data", "Refusal"),
];

/// The fields that hold an actor.
const ACTORS: [&str; 3] = ["actor", "answered_by", "trusted_by"];

/// The shape of what is open in the `message` of `method`, the actors inside it included, and of `fields`, the pointer to
/// an object and the name it gets.
pub(crate) fn of_open(method: &str, message: &Value, fields: &[(&str, String)], reread: Reread) -> Shape {
    let mut notes = Vec::new();
    let mut shape = Shape::new();
    let open = (OPEN.iter())
        .filter(|(of, ..)| of.is_empty() || *of == method)
        .map(|(_, place, name)| (*place, (*name).to_owned()));
    for (place, of) in open.chain(fields.iter().cloned()) {
        if let Some(Value::Object(fields)) = message.pointer(place) {
            notes.extend(fields.keys().map(|name| field(place, &of, name)));
            if let Some(Value::String(code)) = fields.get("code") {
                let code = BTreeMap::from([(code.clone(), Form::default())]);
                shape.insert(format!("{of}.code"), code);
            }
        }
    }
    actors(message, "", &mut notes);
    join(&mut shape, forms(&notes, message, reread));
    shape
}

fn field(place: &str, of: &str, name: &str) -> Note {
    Note {
        place: place.to_owned(),
        of: of.to_owned(),
        name: name.to_owned(),
        is_field: true,
    }
}

/// `name` below `place` as a JSON pointer.
fn below(place: &str, name: &str) -> String {
    format!("{place}/{}", name.replace('~', "~0").replace('/', "~1"))
}

/// Notes the fields of each actor inside `value`, which is at `place`.
fn actors(value: &Value, place: &str, notes: &mut Vec<Note>) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                let place = below(place, name);
                if let (true, Value::Object(actor)) = (ACTORS.contains(&name.as_str()), value) {
                    notes.extend(actor.keys().map(|name| field(&place, "Actor", name)));
                }
                actors(value, &place, notes);
            }
        }
        Value::Array(entries) => {
            for (at, value) in entries.iter().enumerate() {
                actors(value, &format!("{place}/{at}"), notes);
            }
        }
        _ => {}
    }
}

/// Adds `more` to `shape`.
pub(crate) fn join(shape: &mut Shape, more: Shape) {
    for (of, names) in more {
        let known = shape.entry(of).or_default();
        for (name, form) in names {
            let known = known.entry(name).or_default();
            known.required |= form.required;
            known.kinds.extend(form.kinds);
            known.largest = match (known.largest, form.largest) {
                (Some(one), Some(other)) => Some(one.min(other)),
                (one, other) => one.or(other),
            };
        }
    }
}

/// Writes nothing and notes the names it is told.
struct Trace<'a> {
    notes: &'a mut Vec<Note>,
    /// The pointer to the value written now.
    place: String,
    /// The entry of a list that comes next.
    at: usize,
    /// The key of a map whose value comes next.
    key: String,
}

impl Trace<'_> {
    fn note(&mut self, of: &str, name: &str, is_field: bool) {
        if of != RAW {
            self.notes.push(Note {
                place: self.place.clone(),
                of: of.to_owned(),
                name: name.to_owned(),
                is_field,
            });
        }
    }

    fn visit<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.visit_at(self.place.clone(), value)
    }

    fn visit_at<T: Serialize + ?Sized>(&mut self, place: String, value: &T) -> Result<(), Error> {
        value.serialize(Trace {
            notes: self.notes,
            place,
            at: 0,
            key: String::new(),
        })
    }
}

macro_rules! plain {
    ($($method:ident($value:ty)),* $(,)?) => {
        $(fn $method(self, _: $value) -> Result<(), Error> {
            Ok(())
        })*
    };
}

impl<'a> ser::Serializer for Trace<'a> {
    type Ok = ();
    type Error = Error;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Fields<'a>;
    type SerializeStructVariant = Fields<'a>;

    plain! {
        serialize_bool(bool), serialize_i8(i8), serialize_i16(i16), serialize_i32(i32), serialize_i64(i64),
        serialize_u8(u8), serialize_u16(u16), serialize_u32(u32), serialize_u64(u64), serialize_f32(f32),
        serialize_f64(f64), serialize_char(char), serialize_str(&str), serialize_bytes(&[u8]),
        serialize_unit_struct(&'static str),
    }

    fn serialize_none(self) -> Result<(), Error> {
        Ok(())
    }

    fn serialize_some<T: Serialize + ?Sized>(mut self, value: &T) -> Result<(), Error> {
        self.visit(value)
    }

    fn serialize_unit(self) -> Result<(), Error> {
        Ok(())
    }

    fn serialize_unit_variant(mut self, name: &'static str, _: u32, variant: &'static str) -> Result<(), Error> {
        self.note(&format!("enum {name}"), variant, false);
        Ok(())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(mut self, _: &'static str, value: &T) -> Result<(), Error> {
        self.visit(value)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        self.note(&format!("enum {name}"), variant, false);
        self.visit_at(below(&self.place, variant), value)
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self, Error> {
        Ok(self)
    }

    fn serialize_tuple(self, _: usize) -> Result<Self, Error> {
        Ok(self)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, Error> {
        Ok(self)
    }

    fn serialize_tuple_variant(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Self, Error> {
        self.note(&format!("enum {name}"), variant, false);
        self.place = below(&self.place, variant);
        Ok(self)
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self, Error> {
        Ok(self)
    }

    fn serialize_struct(self, name: &'static str, _: usize) -> Result<Fields<'a>, Error> {
        // `named_field!` gives every lone field the same type, so what holds it tells them apart.
        let of = match self.place.rsplit('/').find(|step| step.parse::<usize>().is_err()) {
            Some(holder) if name == "Named" => format!("{name} in {holder}"),
            _ => name.to_owned(),
        };
        Ok(Fields { trace: self, of })
    }

    fn serialize_struct_variant(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Fields<'a>, Error> {
        self.note(&format!("enum {name}"), variant, false);
        self.place = below(&self.place, variant);
        Ok(Fields {
            trace: self,
            of: format!("{name}.{variant}"),
        })
    }
}

macro_rules! entries {
    ($($entries:ident $entry:ident),* $(,)?) => {
        $(impl ser::$entries for Trace<'_> {
            type Ok = ();
            type Error = Error;

            fn $entry<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
                let place = format!("{}/{}", self.place, self.at);
                self.at += 1;
                self.visit_at(place, value)
            }

            fn end(self) -> Result<(), Error> {
                Ok(())
            }
        })*
    };
}

entries! {
    SerializeSeq serialize_element,
    SerializeTuple serialize_element,
    SerializeTupleStruct serialize_field,
    SerializeTupleVariant serialize_field,
}

impl ser::SerializeMap for Trace<'_> {
    type Ok = ();
    type Error = Error;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        self.visit(key)?;
        self.key = match serde_json::to_value(key)? {
            Value::String(key) => key,
            other => other.to_string(),
        };
        Ok(())
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.visit_at(below(&self.place, &self.key), value)
    }

    fn end(self) -> Result<(), Error> {
        Ok(())
    }
}

/// The fields of the struct or variant `of`.
pub(crate) struct Fields<'a> {
    trace: Trace<'a>,
    of: String,
}

impl Fields<'_> {
    /// Notes the variant where `field` is the tag of an enum; the fields after it are that variant's.
    fn tag<T: Serialize + ?Sized>(&mut self, field: &'static str, value: &T) -> Result<(), Error> {
        if INSIDE.contains(&(self.of.as_str(), field)) {
            let variant = serde_json::to_value(value)?;
            let variant = variant.as_str().unwrap_or_default();
            self.trace.note(&format!("enum {}", self.of), variant, false);
            self.of = format!("{}.{variant}", self.of);
        }
        Ok(())
    }
}

macro_rules! fields {
    ($($fields:ident),*) => {
        $(impl ser::$fields for Fields<'_> {
            type Ok = ();
            type Error = Error;

            fn serialize_field<T: Serialize + ?Sized>(&mut self, field: &'static str, value: &T) -> Result<(), Error> {
                self.trace.note(&self.of, field, true);
                self.tag(field, value)?;
                self.trace.visit_at(below(&self.trace.place, field), value)
            }

            fn skip_field(&mut self, field: &'static str) -> Result<(), Error> {
                self.trace.note(&self.of, field, true);
                Ok(())
            }

            fn end(self) -> Result<(), Error> {
                Ok(())
            }
        })*
    };
}

fields!(SerializeStruct, SerializeStructVariant);
