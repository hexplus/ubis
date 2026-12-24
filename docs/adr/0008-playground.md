# 8. The playground runs in the browser

The playground is a static page. Ubis itself runs in it, compiled to WebAssembly, so there is no server that
could see what people paste, that has to be paid for, or that can be attacked.

The program in `crates/playground` reads one question as JSON from its standard input and writes one answer to its
standard output. It is compiled for WASI, and `playground/ubis.js` provides the six functions that it needs. Every
question gets a fresh instance in a worker, so a crash or an endless loop ends with that question.

**Shared links** carry the code of strangers, in the part of the address after `#`, which browsers do not send.
The preview is a frame in which no script may run, and the policy of the page forbids loading anything from
elsewhere. That also keeps images and fonts of pasted code from loading. A browser test opens a hostile link.

**The page's styles are recipes.** So the playground is also a use of Ubis, and its build fails when `ubis check`
finds something.

Considered:

- *`wasm-bindgen`.* The usual way to call Rust from JavaScript. It is a dependency with a tool of its own, for one
  function that takes a string and returns one. Functions exported without it need unsafe code, which is forbidden
  here.
- *A server that runs `ubis`.* Smaller for visitors, who download about 430 kB, but it has every
  disadvantage above.
- *An editor component with highlighting.* Much larger than the rest of the page. Plain text fields also work with
  every keyboard and screen reader.
