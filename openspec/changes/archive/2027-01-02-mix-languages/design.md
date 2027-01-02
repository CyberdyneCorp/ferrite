## Decisions

- **Finished modules in place of a common elaborator.** A front end that finds an instance of an unknown module asks for it with values for its parameters, and gets a flat module. It gives the inputs values, uses placeholders for the outputs, and both are joined at the end. So no front end knows the types or scopes of the other.
- **Joined before latches are checked.** A clock gate in Verilog can then serve registers in VHDL. A gate alone in a module that VHDL uses stays an error, as that module is checked on its own.
- **Modules in VHDL need a component.** It gives the ports their types, as for other tools, and both must agree in direction and width.
- **Unconnected inputs are errors.** Verilog leaves them open and VHDL takes a default value, so either choice would surprise someone.
- Modules that are used several times with the same arguments are elaborated once.
