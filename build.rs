//! Embeds hawgtie.ico as the executable's icon and sets its version details.

fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("hawgtie.ico");
        res.set("ProductName", "hawgtie");
        res.set("FileDescription", "hawgtie");
        res.compile().expect("could not embed hawgtie.ico");
    }
    println!("cargo:rerun-if-changed=hawgtie.ico");
}
