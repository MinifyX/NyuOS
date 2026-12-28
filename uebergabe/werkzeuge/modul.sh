# modul.sh KOPIE MODUL: führt ein Modul aus pruefung auf diesem Windows aus, Ausgabe MODUL-64.txt und MODUL-32.txt in $TMP/ich/modul
D=$TMP/ich/modul; mkdir -p $D/src; cd $D
N=${USERPROFILE//\\//}/Documents/Claude/NyuOS/os
R=$O/zweige/$1/os
cat > Cargo.toml <<X
[package]
name="modul"
version="0.1.0"
edition="2021"
[dependencies]
bridge = { path = "$N/windows/bridge" }
nt = { path = "$N/nt" }
base = { path = "$O/verhalten-32/base" }
[workspace]
[profile.release]
overflow-checks = true
X
cat > src/main.rs <<X
#![allow(dead_code, unused_imports)]
extern crate alloc;
macro_rules! say { (\$(\$t:tt)*) => { println!(\$(\$t)*) } }
pub(crate) use say;
pub fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain([0]).collect() }
#[path = "$R/windows/pruefung/src/$2.rs"]
mod modul;
mod system { #[repr(C)] pub struct Variant([nt::Word; 4]); }
fn main() { print!("{}", unsafe { modul::run() }) }
X
for t in ${T:-x86_64 i686}; do rm -f target/$t-pc-windows-msvc/release/modul.exe; cargo build --release --target $t-pc-windows-msvc 2>&1 | grep -A9 '^error\|^warning: unus'; n=$([ $t = i686 ] && echo 32 || echo 64); target/$t-pc-windows-msvc/release/modul.exe > $2-$n.txt; echo "$n: $? $(wc -l < $2-$n.txt)"; done
