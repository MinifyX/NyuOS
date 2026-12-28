
import sys
seed=int(sys.argv[1],16)
p='kernel/src/desktop/test.rs'; t=open(p,encoding='utf8').read()
t=t.replace('    let seed = random::next() | 1;',f'    let seed = {seed:#x}u64;')
t=t.replace('            let mut done = Vec::new();\n            for _ in 0..6',"""            let mut done = Vec::new();
            {
                let mut old = Surface::new(d.image.bounds().right, d.image.bounds().bottom, 0).unwrap();
                paint::copy(&d.image, &mut old);
                let bounds = d.bounds;
                d.compose(&bounds);
                let wrong = difference(&old, &d.image);
                if !wrong.is_empty() && round > 0 && d.dirty.is_empty() {
                    let mut text = format!("ZZ Runde {round} {} %: {wrong:?} vorige {:?} jetzt {:?}", d.scale.percent(), VORHER.lock().clone(), d.windows.iter().map(|w| (w.id, w.frame, w.style, w.flying)).collect::<Vec<_>>());
                    for image in [&old, &d.image] { for y in 0..12 { text += "\\nZZ "; for x in 0..18 { text += &format!("{:06x} ", image.read(y * 32 + 3)[x * 32 + 3] & 0xffffff); } } text += "\\nZZ"; }
                    panic!("{text}");
                }
            }
            for _ in 0..6""")
t=t.replace('            let wrong = difference(&steps, &d.image);\n','            *VORHER.lock() = format!("{done:?} {:?} Leiste {:#x} {:?}", d.pointer, d.dock.look.0, d.windows.iter().map(|w| (w.id, w.frame, w.style, w.flying)).collect::<Vec<_>>());\n            let wrong = difference(&steps, &d.image);\n')
t=t.replace('            if shown != clock(d) {\n','            if shown != clock(d) {\n                *VORHER.lock() = format!("UHR {done:?}");\n')
t=t.replace('fn difference(','static VORHER: crate::scheduler::Mutex<String> = crate::scheduler::Mutex::new(String::new());\nfn difference(',1)
open(p,'w',encoding='utf8',newline='\n').write(t)
