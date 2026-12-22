// Builds csrc/vplay.c against the FFmpeg 6.1 headers in csrc/include and links the Brick's
// own FFmpeg libraries (libavcodec.so.60 …, copied into build/linklib from the device).
fn main() {
    cc::Build::new().file("csrc/vplay.c").include("csrc/include").opt_level(2).warnings(false).compile("vplay");
    for l in ["avformat", "avcodec", "swscale", "swresample", "avutil"] {
        println!("cargo:rustc-link-lib=dylib={l}");
    }
    println!("cargo:rerun-if-changed=csrc/vplay.c");
}
