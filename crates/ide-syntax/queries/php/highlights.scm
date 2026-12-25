; The names of classes and their like, which tree-sitter-php's own query leaves without a colour.

(class_declaration
  name: (name) @type)

(interface_declaration
  name: (name) @type)

(trait_declaration
  name: (name) @type)

(enum_declaration
  name: (name) @type)

(enum_case
  name: (name) @constant)

(base_clause
  [
    (name) @type
    (qualified_name
      (name) @type)
  ])

(class_interface_clause
  [
    (name) @type
    (qualified_name
      (name) @type)
  ])

(use_declaration
  [
    (name) @type
    (qualified_name
      (name) @type)
  ])

(class_constant_access_expression
  .
  [
    (name) @type
    (qualified_name
      (name) @type)
  ])

(binary_expression
  operator: "instanceof"
  right: [
    (name) @type
    (qualified_name
      (name) @type)
  ])
