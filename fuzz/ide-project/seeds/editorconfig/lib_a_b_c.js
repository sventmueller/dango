lib/a/b/c.js
# EditorConfig is awesome: https://EditorConfig.org
root = true

[*]
end_of_line = lf
insert_final_newline = true
charset = utf-8

[*.{js,py}]
charset = utf-8

[*.py]
indent_style = space
indent_size = 4

[Makefile]
indent_style = tab

[lib/**.js]
indent_style = space
indent_size = 2

[{package.json,.travis.yml}]
indent_style = space
indent_size = 2

[v{1..10}.txt]
tab_width = 8

[file[!0-9].md]
trim_trailing_whitespace = TRUE

[\*.txt]
indent_size = Unset
