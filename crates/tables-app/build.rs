//! Gives the Windows program its icon: the blue TABLES CMS mark.

fn main() {
    println!("cargo:rerun-if-changed=assets/tables-cms.ico");
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/tables-cms.ico");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=The program icon was not embedded: {error}");
        }
    }
}
