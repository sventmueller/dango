; What tree-sitter-cpp's own query leaves without a colour.

((namespace_identifier) @namespace
  (#not-match? @namespace "^[A-Z]"))

(namespace_definition
  name: (_) @namespace)

(destructor_name
  (identifier) @function) @function

(function_declarator
  declarator: (qualified_identifier
    name: (qualified_identifier
      name: (identifier) @function)))
