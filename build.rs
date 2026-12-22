fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/podswitch.ico");
        res.set("ProductName", "PodSwitch");
        res.set("FileDescription", "PodSwitch - move AirPods between your PC and phone");
        res.set("LegalCopyright", "MIT License");
        res.compile().expect("embed icon and version info");
    }
}
