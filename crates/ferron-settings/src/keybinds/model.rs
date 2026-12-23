#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keybind {
    pub index: usize,
    pub keys: String,
    pub title: String,
    pub action: String,
    pub arguments: Vec<String>,
    pub trigger: Trigger,
    pub properties: Vec<Property>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Press,
    Release,
}
