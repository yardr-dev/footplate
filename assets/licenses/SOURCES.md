# Where these licence texts come from

For the packages whose crate ships no licence file and does not offer
Apache-2.0, `scripts/notices.py` puts their project's own text in a release's
NOTICE (its `FROM_PROJECT` table says which package takes which). Each file
here is a byte-for-byte copy from that project's repository, at the commit the
crate in `Cargo.lock` was published from (`.cargo_vcs_info.json` in the crate),
or the nearest one that has the file. All were fetched on 30 December 2026.

| File here | Repository | Commit | File there | Why that commit |
|---|---|---|---|---|
| objc2.txt | https://github.com/madsmtm/objc2 | ee9a7ada2131f5944b8750428e265c15632f2a19 | LICENSE-MIT.txt | The newer crates (objc2 0.6.5, block2 0.6.2, objc2-encode 4.1.0, objc2-foundation 0.3.2) were published from trees whose LICENSE.md names MIT and holds no text. This commit, "Include license text in the repository", adds it. |
| objc2-older.txt | https://github.com/madsmtm/objc2 | e282618be4c3a3b9542957e0c8540e9588472ce8 (tag frameworks-0.2.2) | LICENSE.txt | For the older crates (objc2 0.5.3, objc-sys 0.3.5, objc2-app-kit and objc2-foundation 0.2.2). The file is the same at 4fc083f1 and 5237cbf0, which the first two were published from. Its copyright holder is not the newer file's, so every objc2 package takes both. |
| harfrust.txt | https://github.com/harfbuzz/harfrust | efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca (tag 0.5.2) | LICENSE | Published from it. |
| pulp.txt | https://github.com/sarah-quinones/pulp | 5eb07fd7b68edf0a5e19f71737d315f72a510295 (tag pulp-wasm-simd-flag-v0.1.1) | LICENSE | Published from it. |
| rust-i18n.txt | https://github.com/longbridge/rust-i18n | 5f3ea5ba03395f2f2908e3587e01788cfdfd3555 (tag v4.2.4) | LICENSE | Published from it. |
| seahash.txt | https://gitlab.redox-os.org/redox-os/seahash | 3088c5c912b70b586d27bf553fbe964e025a2c89 | LICENSE | seahash 4.1.0 (94b632ae) has no licence file. This is the commit after it, "fix: add missing MIT license text". The file has no copyright line. |
| taffy.txt | https://github.com/DioxusLabs/taffy | 0064bd54cbe38bf1d8bcd6ec6ab0704d45fb048a (tag v0.15.1) | LICENSE | Published from it. |
| webview2-rs.txt | https://github.com/wravery/webview2-rs | edc2caf886175ccaebe86078c9cfe1ae2a187328 | LICENSE | webview2-com and webview2-com-sys 0.39.1 were published from it. The repository has no tags. |
| xim-rs.txt | https://github.com/Riey/xim-rs | 65f77e44524ba487285a63aac4080faf2c05b4ed | LICENSE | xim-ctext 0.3.0 was published from it. The file is the same at 7300de35, which xim-parser 0.2.2 was published from. The repository has no tags. |
| rquickjs.txt | https://github.com/DelSkayn/rquickjs | 65683b3eb73a1818287357ddf2c3fddd23d281d4 (tag v0.15.0) | LICENSE | rquickjs-core and rquickjs-sys were published from it. |

`Apache-2.0.txt` is the licence's own text, from
https://www.apache.org/licenses/LICENSE-2.0.txt. It stands for the Rust
standard library and for the packages that offer Apache-2.0 and ship no licence
file.
