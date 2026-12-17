use crate::net::{is_canonical_loopback_host, normalize_base_url};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use url::Url;

/// Metadata describing a Traylet module for Settings and host registration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleDescriptor {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub supports_connection_test: bool,
    pub schema: ConfigSchema,
}

/// Declarative configuration schema rendered automatically by Settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigSchema {
    pub sections: Vec<ConfigSection>,
}

/// A logical section inside a module's Settings page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigSection {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub fields: Vec<ConfigField>,
}

/// Typed field descriptor inside a `ConfigSection`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigField {
    pub key: String,
    pub label: String,
    pub description: Option<String>,
    pub kind: FieldKind,
    pub default: FieldValue,
    pub required: bool,
    pub placeholder: Option<String>,
}

/// Supported UI field types for schema-driven Settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FieldKind {
    Bool,
    Int {
        min: i64,
        max: i64,
        unit: Option<String>,
    },
    Text,
    Url {
        allow_empty: bool,
    },
    FilePath {
        hint: Option<String>,
    },
    KeyValueMap {
        key_label: String,
        value_label: String,
        example_pairs: Vec<(String, String)>,
    },
    Enum {
        options: Vec<EnumOption>,
    },
}

/// Selectable option for `FieldKind::Enum`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnumOption {
    pub value: String,
    pub label: String,
}

/// Typed default or current value for a schema field.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum FieldValue {
    Bool(bool),
    Int(i64),
    String(String),
    Map(BTreeMap<String, String>),
}

/// Field-level validation error produced when saving configuration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ValidationError {
    pub key: String,
    pub message: String,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.key, self.message)
    }
}

/// Validate a module's TOML table against its declared `ConfigSchema`.
pub fn validate_module_table(
    schema: &ConfigSchema,
    table: &toml::map::Map<String, toml::Value>,
) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    for section in &schema.sections {
        for field in &section.fields {
            validate_field(field, table.get(&field.key), &mut errors);
        }
    }
    errors
}

fn validate_field(
    field: &ConfigField,
    value: Option<&toml::Value>,
    errors: &mut Vec<ValidationError>,
) {
    let Some(val) = value else {
        if field.required {
            errors.push(ValidationError {
                key: field.key.clone(),
                message: format!("{} is required", field.label),
            });
        }
        return;
    };

    match &field.kind {
        FieldKind::Bool => {
            if !val.is_bool() {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be true or false", field.label),
                });
            }
        }
        FieldKind::Int { min, max, .. } => {
            let Some(n) = val.as_integer() else {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be an integer", field.label),
                });
                return;
            };
            if n < *min || n > *max {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be between {} and {}", field.label, min, max),
                });
            }
        }
        FieldKind::Text => {
            let Some(s) = val.as_str() else {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be text", field.label),
                });
                return;
            };
            if field.required && s.trim().is_empty() {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} cannot be empty", field.label),
                });
            }
        }
        FieldKind::Url { allow_empty } => {
            let Some(s) = val.as_str() else {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be a URL string", field.label),
                });
                return;
            };
            let trimmed = s.trim();
            if trimmed.is_empty() {
                if !allow_empty {
                    errors.push(ValidationError {
                        key: field.key.clone(),
                        message: format!("{} cannot be empty", field.label),
                    });
                }
                return;
            }
            if normalize_base_url(trimmed).is_empty() {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be a valid http:// or https:// URL", field.label),
                });
            }
        }
        FieldKind::FilePath { .. } => {
            if !val.is_str() {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be a file path string", field.label),
                });
            }
        }
        FieldKind::KeyValueMap { .. } => {
            let Some(map) = val.as_table() else {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be a key-value table", field.label),
                });
                return;
            };
            for (k, v) in map {
                if k.trim().is_empty() || !v.is_str() {
                    errors.push(ValidationError {
                        key: field.key.clone(),
                        message: format!(
                            "{} entries must have non-empty keys and string values",
                            field.label
                        ),
                    });
                    break;
                }
            }
        }
        FieldKind::Enum { options } => {
            let Some(s) = val.as_str() else {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} must be a string option", field.label),
                });
                return;
            };
            if !options.iter().any(|opt| opt.value == s) {
                errors.push(ValidationError {
                    key: field.key.clone(),
                    message: format!("{} has unsupported option '{}'", field.label, s),
                });
            }
        }
    }
}

/// Helper to check whether a configured URL uses HTTP over a non-loopback host.
pub fn is_insecure_token_endpoint(raw_url: &str) -> bool {
    let normalized = normalize_base_url(raw_url);
    let Ok(parsed) = Url::parse(&normalized) else {
        return false;
    };
    if parsed.scheme() != "http" {
        return false;
    }
    parsed
        .host_str()
        .map(|h| !is_canonical_loopback_host(h))
        .unwrap_or(true)
}
