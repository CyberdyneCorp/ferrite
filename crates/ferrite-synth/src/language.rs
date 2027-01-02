//! Chooses the front end by the names of the files, and lets one design use several languages.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use ferrite_base::{Diagnostic, Diagnostics, Severity, SourceMap};
use ferrite_ir::{Argument, Module, OtherLanguage, same_name};
use ferrite_verilog::{Compiled, Options};

/// Changes of the language from the top module down.
const MAX_CHANGES: u32 = 30;

/// Compiles source texts, each given with its name, as [`ferrite_verilog::compile`] does.
///
/// Files that end in `.vhd` or `.vhdl` are VHDL, and all others are Verilog. Modules can have
/// instances of those in the other language. VHDL has neither macros nor includes: if all files
/// are VHDL, defined macros are an error.
#[must_use]
pub fn compile(files: Vec<(String, String)>, options: &Options<'_>) -> Compiled {
    let (vhdl, verilog): (Vec<_>, Vec<_>) = files.into_iter().partition(|(name, _)| is_vhdl(name));
    if vhdl.is_empty() {
        return ferrite_verilog::compile(verilog, options);
    }
    if verilog.is_empty() {
        if !options.defines.is_empty() {
            return refused("macros can only be defined for Verilog files");
        }
        let ferrite_vhdl::Compiled { module, problems, sources } =
            ferrite_vhdl::compile(vhdl, &ferrite_vhdl::Options { top: options.top });
        return Compiled { module, problems, sources };
    }
    let (mut problems, mut sources) = (Diagnostics::default(), SourceMap::default());
    let verilog = ferrite_verilog::Library::read(verilog, options, &mut sources, &mut problems);
    let vhdl = ferrite_vhdl::Library::read(vhdl, &mut sources, &mut problems);
    let mut module = None;
    if let (Some(verilog), Some(vhdl)) = (verilog, vhdl) {
        let sources = &sources;
        let design =
            Design { verilog, vhdl, sources, ready: RefCell::default(), changes: Cell::new(0) };
        module = design.elaborate(options.top, &mut problems);
    }
    Compiled { module, problems, sources }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Language {
    Verilog,
    Vhdl,
}

/// What is known of a module with its arguments. `None` after an error.
type Ready = HashMap<(Language, String, Vec<Argument>), Option<Rc<Module>>>;

/// A design in both languages.
struct Design<'a> {
    verilog: ferrite_verilog::Library,
    vhdl: ferrite_vhdl::Library,
    sources: &'a SourceMap,
    /// Modules that the other language has asked for.
    ready: RefCell<Ready>,
    /// Changes of the language above the module that is being elaborated.
    changes: Cell<u32>,
}

impl Design<'_> {
    fn elaborate(&self, top: Option<&str>, problems: &mut Diagnostics) -> Option<Module> {
        let message = match self.find_top(top) {
            Ok((language, name)) => return self.run(language, name, &[], problems),
            Err(message) => message,
        };
        problems.push(Diagnostic { severity: Severity::Error, span: None, message });
        None
    }

    fn find_top(&self, top: Option<&str>) -> Result<(Language, &str), String> {
        let modules = self.verilog.modules().map(|name| (Language::Verilog, name));
        let all = modules.chain(self.vhdl.entities().map(|name| (Language::Vhdl, name)));
        let list = |found: &[(Language, &str)]| {
            found.iter().map(|(_, name)| format!("`{name}`")).collect::<Vec<_>>().join(", ")
        };
        let fits = |&(language, name): &(Language, &str)| match (top, language) {
            (Some(top), Language::Verilog) => name == top,
            (Some(top), Language::Vhdl) => name.eq_ignore_ascii_case(top),
            (None, _) => {
                let mut used = self.verilog.used().chain(self.vhdl.used());
                !used.any(|used| used.eq_ignore_ascii_case(name))
            }
        };
        let found: Vec<_> = all.filter(fits).collect();
        match (&found[..], top) {
            (&[only], _) => Ok(only),
            ([], Some(top)) => Err(format!("there is no module or entity `{top}`")),
            ([], None) => Err("there is no top module".to_owned()),
            (_, Some(top)) => Err(format!("`{top}` is there in both Verilog and VHDL")),
            (found, None) => Err(format!("name the top module, which could be {}", list(found))),
        }
    }

    fn run(
        &self,
        language: Language,
        name: &str,
        arguments: &[Argument],
        problems: &mut Diagnostics,
    ) -> Option<Module> {
        match language {
            Language::Verilog => {
                let others = From { design: self, other: Language::Vhdl };
                self.verilog.elaborate(Some(name), arguments, &others, problems)
            }
            Language::Vhdl => {
                let others = From { design: self, other: Language::Verilog };
                self.vhdl.elaborate(Some(name), arguments, &others, self.sources, problems)
            }
        }
    }

    fn find(&self, language: Language, name: &str) -> Option<&str> {
        match language {
            Language::Verilog => same_name(self.verilog.modules(), name),
            Language::Vhdl => same_name(self.vhdl.entities(), name),
        }
    }
}

/// What one language sees of the other one.
struct From<'a> {
    design: &'a Design<'a>,
    other: Language,
}

impl OtherLanguage for From<'_> {
    fn has(&self, name: &str) -> bool {
        self.design.find(self.other, name).is_some()
    }

    fn elaborate(
        &self,
        name: &str,
        arguments: &[Argument],
        problems: &mut Diagnostics,
    ) -> Option<Rc<Module>> {
        let Self { design, other } = *self;
        let name = design.find(other, name)?;
        let key = (other, name.to_owned(), arguments.to_vec());
        if let Some(ready) = design.ready.borrow().get(&key) {
            return ready.clone();
        }
        if design.changes.get() >= MAX_CHANGES {
            let message = format!("`{name}` is nested too deeply, or contains itself");
            problems.push(Diagnostic { severity: Severity::Error, span: None, message });
            return None;
        }
        design.changes.set(design.changes.get() + 1);
        let module = design.run(other, name, arguments, problems).map(Rc::new);
        design.changes.set(design.changes.get() - 1);
        design.ready.borrow_mut().insert(key, module.clone());
        module
    }
}

fn is_vhdl(name: &str) -> bool {
    let extension = Path::new(name).extension();
    extension.is_some_and(|end| end.eq_ignore_ascii_case("vhd") || end.eq_ignore_ascii_case("vhdl"))
}

fn refused(message: &str) -> Compiled {
    let mut problems = Diagnostics::default();
    let message = message.to_owned();
    problems.push(Diagnostic { severity: Severity::Error, span: None, message });
    Compiled { module: None, problems, sources: SourceMap::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VHDL: &str = "entity t is port (a : in bit; y : out bit); end;
        architecture rtl of t is begin y <= not a; end;";
    const VERILOG: &str = "module t(input a, output y); assign y = ~a; endmodule";

    fn run(files: &[(&str, &str)], defines: &[(String, String)]) -> Compiled {
        let files = files.iter().map(|&(name, text)| (name.to_owned(), text.to_owned())).collect();
        compile(files, &Options { top: None, defines, include: &|_| None })
    }

    fn message(compiled: &Compiled) -> &str {
        compiled.problems.list().first().map_or("", |problem| &problem.message)
    }

    #[test]
    fn the_name_of_a_file_tells_its_language() {
        for file in [("t.vhd", VHDL), ("t.vhdl", VHDL), ("T.VHD", VHDL), ("t.v", VERILOG)] {
            let compiled = run(&[file], &[]);
            assert!(compiled.module.is_some(), "{}: {}", file.0, message(&compiled));
        }
    }

    /// A design in both languages with its problems.
    fn mixed(verilog: &str, vhdl: &str) -> (Option<Module>, String) {
        let compiled = run(&[("a.v", verilog), ("b.vhd", vhdl)], &[]);
        let messages = compiled.problems.list().iter().map(|one| one.render(&compiled.sources));
        (compiled.module, messages.collect())
    }

    const CHILD: &str = "library ieee; use ieee.std_logic_1164.all;
        entity child is generic (width : positive := 2);
        port (clk : in std_logic; a : in std_logic_vector(width - 1 downto 0);
              q : out std_logic_vector(width - 1 downto 0)); end;
        architecture rtl of child is begin
        process (clk) begin if rising_edge(clk) then q <= a; end if; end process; end;";

    #[test]
    fn modules_can_use_entities() {
        let verilog = "module top(input clk, input [2:0] a, output [2:0] q);
            child #(.WIDTH(3)) u(.clk(clk), .A(a), .q(q)); endmodule";
        let (module, problems) = mixed(verilog, CHILD);
        let module = module.expect("the design is right");
        assert!(problems.is_empty(), "{problems}");
        assert_eq!(module.name, "top");
        assert_eq!(module.registers[0].names, ["u.q[0]", "u.q[1]", "u.q[2]"]);
    }

    #[test]
    fn wrong_instances_of_entities_are_errors() {
        for (instance, part) in [
            ("child u(.clk(clk), .b(a), .q(q));", "`b`"),
            ("child u(.clk(clk), .q(q));", "`a`"),
            ("child u(.clk(clk), .a(), .q(q));", "needs a value"),
            ("child u(.*);", "`.*`"),
            ("child u(clk, a, q, a);", "more connections"),
            ("child u(.clk(clk), .a(a), .A(a), .q(q));", "twice"),
            ("child #(.depth(3)) u(clk, a, q);", "`depth`"),
            ("child #(.width(0)) u(clk, a, q);", "is not from 1 to"),
            ("child #(3, 4) u(clk, a, q);", "generic"),
        ] {
            let verilog = format!(
                "module top(input clk, input [1:0] a, output [1:0] q);\n{instance}\nendmodule"
            );
            let (module, problems) = mixed(&verilog, CHILD);
            assert!(module.is_none() && problems.contains(part), "{instance}: {problems}");
        }
    }

    /// An entity around the component `child` with these ports.
    fn around(ports: &str, map: &str) -> String {
        format!(
            "library ieee; use ieee.std_logic_1164.all;
            entity top is port (a : in std_logic_vector(1 downto 0);
                                q : out std_logic_vector(1 downto 0)); end;
            architecture rtl of top is
            component child is port ({ports}); end component;
            begin u : child port map ({map}); end;"
        )
    }

    #[test]
    fn components_must_fit_their_modules() {
        const MODULE: &str =
            "module Child(input [1:0] A, output [1:0] q); assign q = ~A; endmodule";
        let vector = "std_logic_vector(1 downto 0)";
        let right = format!("a : in {vector}; q : out {vector}");
        let (module, problems) = mixed(MODULE, &around(&right, "a, q"));
        assert!(module.is_some() && problems.is_empty(), "{problems}");
        for (ports, map, part) in [
            (format!("q : out {vector}"), "q", "lacks the input `A`"),
            (format!("a : in std_logic; q : out {vector}"), "a(0), q", "1 bits here, but 2"),
            (format!("a : in {vector}; q : in {vector}"), "a, a", "direction"),
            (format!("{right}; r : out std_logic"), "a, q, open", "no port `r`"),
        ] {
            let (module, problems) = mixed(MODULE, &around(&ports, map));
            assert!(module.is_none() && problems.contains(part), "{ports}: {problems}");
        }
    }

    #[test]
    fn a_design_in_two_languages_cannot_contain_itself() {
        let vhdl = around("a : in std_logic_vector(1 downto 0)", "a");
        let verilog = "module child(input [1:0] a); wire [1:0] q; top u(a, q); endmodule";
        let files = [("a.v", verilog), ("b.vhd", &vhdl[..])].map(|(n, t)| (n.into(), t.into()));
        let options = Options { top: Some("TOP"), defines: &[], include: &|_| None };
        let compiled = compile(files.to_vec(), &options);
        assert!(compiled.module.is_none());
        assert!(message(&compiled).contains("contains itself"), "{}", message(&compiled));
    }

    #[test]
    fn the_top_module_may_be_in_any_language() {
        let (module, problems) = mixed(VERILOG, CHILD);
        assert!(module.is_none() && problems.contains("could be `t`, `child`"), "{problems}");
        let (module, problems) = mixed(VERILOG, VHDL);
        assert!(module.is_none() && problems.contains("could be `t`, `t`"), "{problems}");
    }

    #[test]
    fn macros_are_an_error_for_vhdl() {
        let compiled = run(&[("a.vhd", VHDL)], &[("WIDTH".to_owned(), "8".to_owned())]);
        assert!(compiled.module.is_none());
        assert!(message(&compiled).contains("macros"));
    }
}
