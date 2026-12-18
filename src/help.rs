//! The help topics: Markdown files from `docs/`, built into the program so Help works offline.
//! The same files read well on GitHub.

pub struct Topic {
    /// Heading the topic is listed under.
    pub group: &'static str,
    pub title: &'static str,
    /// The file's name, which is how links between topics find their target.
    pub file: &'static str,
    pub text: &'static str,
}

macro_rules! topic {
    ($group:expr, $title:expr, $dir:expr, $file:expr) => {
        Topic {
            group: $group,
            title: $title,
            file: $file,
            text: include_str!(concat!("../docs/", $dir, $file)),
        }
    };
}

pub const TOPICS: &[Topic] = &[
    topic!("Start here", "Welcome", "", "index.md"),
    topic!("Tutorials", "1. Your first five minutes", "tutorials/", "01-first-look.md"),
    topic!("Tutorials", "2. Stop a runaway program", "tutorials/", "02-runaway-program.md"),
    topic!("Tutorials", "3. Find what is slowing your PC", "tutorials/", "03-what-is-slow.md"),
    topic!("Tutorials", "4. Is this program safe?", "tutorials/", "04-is-it-safe.md"),
    topic!("Tutorials", "5. Make your PC start faster", "tutorials/", "05-faster-startup.md"),
    topic!("Tutorials", "6. Control Windows services", "tutorials/", "06-services.md"),
    topic!("Tutorials", "7. Work without the mouse", "tutorials/", "07-keyboard-only.md"),
    topic!("Tutorials", "8. Let Claude use hawgtie", "tutorials/", "08-claude-mcp.md"),
    topic!("Reference", "The window", "reference/", "window.md"),
    topic!("Reference", "Overview", "reference/", "overview.md"),
    topic!("Reference", "Processes", "reference/", "processes.md"),
    topic!("Reference", "Process details and safety checks", "reference/", "details.md"),
    topic!("Reference", "Performance", "reference/", "performance.md"),
    topic!("Reference", "Services", "reference/", "services.md"),
    topic!("Reference", "Startup", "reference/", "startup.md"),
    topic!("Reference", "Keyboard shortcuts", "reference/", "shortcuts.md"),
    topic!("Reference", "MCP server", "reference/", "mcp.md"),
    topic!("Reference", "Privacy, limits and troubleshooting", "reference/", "privacy.md"),
    topic!("Reference", "Licenses", "reference/", "licenses.md"),
];

/// The topic a link points at: links name a file, with or without folders and an anchor.
pub fn topic_for_link(link: &str) -> Option<usize> {
    let file = link.split('#').next()?.rsplit('/').next()?;
    TOPICS.iter().position(|t| t.file == file)
}

/// A screenshot used by the topics, by file name. They are built in, like the text.
pub fn picture(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "about.png" => include_bytes!("../docs/img/about.png"),
        "overview.png" => include_bytes!("../docs/img/overview.png"),
        "processes.png" => include_bytes!("../docs/img/processes.png"),
        "performance.png" => include_bytes!("../docs/img/performance.png"),
        "memory.png" => include_bytes!("../docs/img/memory.png"),
        "services.png" => include_bytes!("../docs/img/services.png"),
        "startup.png" => include_bytes!("../docs/img/startup.png"),
        _ => return None,
    })
}

/// Pictures that are photographs, which keep their own colours in every theme.
pub fn is_photo(name: &str) -> bool {
    name == "about.png"
}
