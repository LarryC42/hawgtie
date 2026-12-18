//! Embeds hogtie.ico as the executable's icon and sets its version details.

fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("hogtie.ico");
        res.set("ProductName", "hogtie");
        res.set("FileDescription", "hogtie");
        res.compile().expect("could not embed hogtie.ico");
    }
    println!("cargo:rerun-if-changed=hogtie.ico");
}
