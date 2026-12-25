//! Pack components on Playground's world. The store, the schemas and the validated write are the kernel's
//! (`ob_kernel::ext`); which entities can carry components is `PlaygroundState::accepts_components`.

pub use ob_kernel::ext::{
    apply_set_field, ComponentDef, ExtError, ExtSchemas, ExtStore, FieldDef, PackHealth,
};

#[cfg(test)]
mod tests;
