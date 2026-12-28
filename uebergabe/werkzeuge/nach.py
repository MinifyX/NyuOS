import sys
seed=int(sys.argv[1],16); rnd=sys.argv[2]
p='kernel/src/desktop/test.rs'; t=open(p,encoding='utf8').read()
t=t.replace('    let seed = random::next() | 1;',f'    let seed = {seed:#x}u64;')
a='''                d.paint();
            }
            if steps.bounds()'''
assert t.count(a)==1
t=t.replace(a,'''                let vorher = alloc::format!("{:?}", d.dirty);
                d.paint();
                if round == RUNDE {
                    let mut now = Surface::new(d.image.bounds().right, d.image.bounds().bottom, 0).unwrap();
                    paint::copy(&d.image, &mut now);
                    let bounds = d.bounds;
                    d.compose(&bounds);
                    let wrong = difference(&now, &d.image);
                    zz.push(alloc::format!("\\nZZ {step}: {wrong:?} Start {} Menü {:?} Meldungen {} bewegt {:?} under {:?} dirty {vorher}", d.start.open, d.menu_area(), d.notices.len(), [d.is_moving(0), d.is_moving(1)], d.under));
                    paint::copy(&now, &mut d.image);
                }
            }
            if steps.bounds()'''.replace('RUNDE',rnd))
assert t.count('            let mut done = Vec::new();\n')==1
t=t.replace('            let mut done = Vec::new();\n','            let mut done = Vec::new(); let mut zz: Vec<String> = Vec::new();\n')
t=t.replace('wrong:?}, zerlegt {split:?} nach','wrong:?} {} zerlegt {split:?} nach').replace('{seed:#x}", d.scale','{seed:#x}", zz.concat(), d.scale')
t=t.replace('let mut zz: Vec<String> = Vec::new();','''let mut zz: Vec<String> = Vec::new();
            if round + 1 >= RUNDE {
                let vorher = alloc::format!("{:?}", d.dirty);
                let bounds = d.bounds;
                let falsch = d.stale(&bounds);
                let w = d.wallpaper.as_ref().map(|w| (w.bounds(), w.read(0)[0], w.read(300)[300]));
                let text = alloc::format!("\\nZZ vor der Runde {round}: {falsch:x?} dirty {vorher} Papier {w:?} Farbe {:?} bewegt {:?} Zeit {} Scale {}", d.tint, [d.motions[0].is_some(), d.motions[1].is_some()], time::now() / 1000000, d.scale.percent());
                VORHER.lock().push_str(&text);
            }'''.replace('RUNDE',rnd))
t=t.replace('zz.concat()','VORHER.lock().clone() + &zz.concat()').replace('fn difference(','static VORHER: crate::scheduler::Mutex<String> = crate::scheduler::Mutex::new(String::new());\nfn difference(',1)
open(p,'w',encoding='utf8',newline='\n').write(t)
