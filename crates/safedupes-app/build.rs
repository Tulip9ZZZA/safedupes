fn main() {
    println!("cargo:rerun-if-changed=../../assets/safedupes.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/safedupes.ico");
        res.compile()
            .expect("failed to compile Windows icon resource");
    }
}
