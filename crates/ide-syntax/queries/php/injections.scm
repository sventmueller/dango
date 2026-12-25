; The HTML around PHP's tags is one document, and a heredoc is written in the language its delimiter names.

((text) @injection.content
  (#set! injection.language "html")
  (#set! injection.combined))

(heredoc
  (heredoc_body) @injection.content
  (heredoc_end) @injection.language)

(nowdoc
  (nowdoc_body) @injection.content
  (heredoc_end) @injection.language)
