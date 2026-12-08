- DOING Review Logseq directive blocks
  #+BEGIN_TIP
  This callout is part of the task's own text.
  #+END_TIP
  - #+BEGIN_QUOTE
    本地编码助手可以在离线环境中提供帮助，详见 [[Local coding models]]。

    This is a second paragraph with **emphasis**.
    #+END_QUOTE
  - #+BEGIN_NOTE
    Links and **formatting** still work in a callout.
    #+END_NOTE
  - #+BEGIN_WARNING
    Review changes before applying them.
    #+END_WARNING
  - #+BEGIN_SRC rust
    fn main() {
        println!("Hello, [[literal]]");
    }
    #+END_SRC
  - #+BEGIN_COMMENT
    This comment should never be displayed.
    #+END_COMMENT
