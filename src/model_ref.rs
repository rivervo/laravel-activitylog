//! A model of any type, as an activity's subject or causer: the polymorphic `subject` and `causer`
//! relations of the PHP package's `Activity` model.

use std::any::{Any, TypeId};
use std::fmt;
use std::sync::Arc;

use laravel::db::Value;
use laravel::model::Model;
use serde::Serialize;
use serde_json::{Map, Value as Json};

/// A model of any type that an activity is performed on or caused by.
///
/// It keeps the model's morph name and key, which the activity stores in its `*_type` and `*_id`
/// columns, and the model itself, for description placeholders such as `:subject.name` and for
/// [`downcast`](Self::downcast).
#[derive(Clone)]
pub struct ModelRef {
    morph: &'static str,
    name: &'static str,
    key: Result<Option<i64>, String>,
    columns: Vec<(&'static str, Value<'static>)>,
    json: Json,
    type_id: TypeId,
    model: Arc<dyn Any + Send + Sync>,
}

impl ModelRef {
    /// Refers to `model`.
    pub fn of<M: Model + Serialize>(model: &M) -> Self {
        let columns = M::META
            .columns
            .iter()
            .map(|field| (field.name, (field.value)(model).into_owned()))
            .collect();

        Self {
            morph: M::META.morph,
            name: M::META.name,
            key: integer_key::<M>(model),
            columns,
            json: serde_json::to_value(model).unwrap_or(Json::Null),
            type_id: TypeId::of::<M>(),
            model: Arc::new(model.clone()),
        }
    }

    /// The morph name the activity stores in its `*_type` column, such as `user`.
    pub fn morph_type(&self) -> &'static str {
        self.morph
    }

    /// The model's key, which the activity stores in its `*_id` column.
    ///
    /// # Errors
    ///
    /// Fails when the model's key isn't an integer: the `activity_log` table keeps keys in
    /// integer columns, as `nullableMorphs` creates them in the PHP package.
    pub fn key(&self) -> laravel::Result<Option<i64>> {
        self.key.clone().map_err(laravel::Error::msg)
    }

    pub(crate) fn key_or_none(&self) -> Option<i64> {
        self.key.clone().ok().flatten()
    }

    /// Whether this is a `M`.
    pub fn is<M: Model>(&self) -> bool {
        self.type_id == TypeId::of::<M>()
    }

    /// The model, when it's a `M`.
    pub fn downcast<M: Model>(&self) -> Option<&M> {
        self.model.downcast_ref::<M>()
    }

    pub(crate) fn type_id(&self) -> TypeId {
        self.type_id
    }

    pub(crate) fn model(&self) -> &(dyn Any + Send + Sync) {
        &*self.model
    }

    /// The model's columns, as `getAttributes()` returns them in the PHP package, with timestamps
    /// formatted as Laravel serializes dates.
    pub fn attributes(&self) -> Map<String, Json> {
        self.columns
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value_to_json(value, false)))
            .collect()
    }

    /// Reads `path` from the model, such as `name` or `user.name`, as the PHP package's
    /// `data_get($model, $path)` does: the model's columns first, then the model's serialized form,
    /// which includes loaded relations. `None` when the model has no such value.
    pub fn get(&self, path: &str) -> Option<Json> {
        let mut segments = path.split('.');
        let first = segments.next()?;
        let mut current = match self.columns.iter().find(|(name, _)| *name == first) {
            Some((_, value)) => value_to_json(value, false),
            None => self.json.get(first)?.clone(),
        };

        for segment in segments {
            current = step(&current, segment)?.clone();
        }

        Some(current)
    }
}

impl fmt::Debug for ModelRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ModelRef")
            .field("model", &self.name)
            .field("morph", &self.morph)
            .field("key", &self.key)
            .finish()
    }
}

/// The integer key of `model`, `Ok(None)` for none, or the error for a key that isn't an integer.
fn integer_key<M: Model>(model: &M) -> Result<Option<i64>, String> {
    match serde_json::to_value(M::META.key.get(model)) {
        Ok(Json::Null) => Ok(None),
        Ok(Json::Number(number)) => number.as_i64().map(Some).ok_or_else(|| not_integer::<M>()),
        _ => Err(not_integer::<M>()),
    }
}

fn not_integer<M: Model>() -> String {
    format!(
        "the activity log stores integer keys in `subject_id` and `causer_id`, but `{}`'s key isn't an integer",
        M::META.name
    )
}

/// One step of a `data_get` path into JSON: an object's key or an array's index.
pub(crate) fn step<'a>(value: &'a Json, segment: &str) -> Option<&'a Json> {
    match value {
        Json::Object(object) => object.get(segment),
        Json::Array(items) => segment.parse::<usize>().ok().and_then(|index| items.get(index)),
        _ => None,
    }
}

/// Reads a dot-separated `path` from JSON, as `data_get` does.
pub(crate) fn data_get<'a>(value: &'a Json, path: &str) -> Option<&'a Json> {
    if path.is_empty() {
        return Some(value);
    }

    path.split('.').try_fold(value, step)
}

/// Sets a dot-separated `path` in a JSON object, creating objects on the way, as `data_set` does.
pub(crate) fn data_set(target: &mut Map<String, Json>, path: &str, value: Json) {
    let mut segments = path.split('.').peekable();
    let mut current = target;

    while let Some(segment) = segments.next() {
        if segments.peek().is_none() {
            current.insert(segment.to_owned(), value);
            return;
        }

        let entry = current
            .entry(segment.to_owned())
            .or_insert_with(|| Json::Object(Map::new()));

        if !entry.is_object() {
            *entry = Json::Object(Map::new());
        }

        current = entry.as_object_mut().expect("the entry was just made an object");
    }
}

/// A column's value as JSON.
///
/// Timestamps are formatted as Laravel's `serializeDate` formats them, such as
/// `2024-01-01T10:00:00.000000Z`, unless `raw`, which keeps the form the database stores, as
/// `getAttributeFromArray` does.
pub(crate) fn value_to_json(value: &Value<'_>, raw: bool) -> Json {
    fn json<T: Serialize>(value: &Option<T>) -> Json {
        serde_json::to_value(value).unwrap_or(Json::Null)
    }

    match value {
        Value::Boolean(value) => json(value),
        Value::SmallInteger(value) => json(value),
        Value::Integer(value) => json(value),
        Value::BigInteger(value) => json(value),
        Value::UnsignedInteger(value) => json(value),
        Value::Real(value) => json(value),
        Value::Double(value) => json(value),
        Value::Text(value) => json(value),
        Value::Binary(value) => json(value),
        Value::Date(value) => value.map_or(Json::Null, |date| Json::String(date.to_string())),
        Value::Time(value) => value.map_or(Json::Null, |time| Json::String(time.to_string())),
        Value::DateTime(value) => value.map_or(Json::Null, |datetime| {
            Json::String(if raw {
                datetime.strftime("%Y-%m-%d %H:%M:%S").to_string()
            } else {
                datetime.strftime("%Y-%m-%dT%H:%M:%S%.6f").to_string()
            })
        }),
        Value::Timestamp(value) => value.map_or(Json::Null, |timestamp| {
            Json::String(if raw {
                timestamp.strftime("%Y-%m-%d %H:%M:%S").to_string()
            } else {
                timestamp.strftime("%Y-%m-%dT%H:%M:%S%.6fZ").to_string()
            })
        }),
        Value::Decimal(value) => value
            .as_ref()
            .map_or(Json::Null, |decimal| Json::String(decimal.to_string())),
        Value::Json(value) => json(value),
        Value::Uuid(value) => json(value),
        Value::Ulid(value) => json(value),
        Value::Vector(value) => json(value),
        _ => Json::Null,
    }
}

/// Whether a column's value is SQL NULL.
pub(crate) fn is_null(value: &Value<'_>) -> bool {
    value_to_json(value, true).is_null()
}
