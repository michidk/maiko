use crate::{
    build::assembly,
    finish::finish,
    image::Image,
    kit::{Kit, Target},
    prepare::{Files, Options, prepare},
};
use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

fn error(message: String) -> JsValue {
    JsValue::from_str(&message)
}
/// `[args, output]` as the worker expects a tool invocation.
fn command(args: Vec<String>, output: String) -> Array {
    let command = Array::new();
    command.push(&args.into_iter().map(JsValue::from).collect::<Array>());
    command.push(&output.into());
    command
}

fn to_js(files: Files) -> Result<JsValue, JsValue> {
    let object = Object::new();
    for (name, bytes) in files {
        Reflect::set(&object, &name.into(), &Uint8Array::from(bytes.as_slice()))?;
    }
    Ok(object.into())
}
fn from_js(value: JsValue) -> Result<Files, JsValue> {
    if !value.is_object() {
        return Err(error("Expected compiler files".into()));
    }
    let mut files = Files::new();
    for key in Object::keys(&Object::from(value.clone())) {
        let name = key
            .as_string()
            .ok_or_else(|| error("Invalid compiler filename".into()))?;
        if !crate::kit::safe_path(&name) {
            return Err(error("Unsafe compiler filename".into()));
        }
        let bytes = Reflect::get(&value, &key)?;
        if !bytes.is_instance_of::<Uint8Array>() {
            return Err(error("Expected byte arrays".into()));
        }
        files.insert(name, Uint8Array::new(&bytes).to_vec());
    }
    Ok(files)
}

#[wasm_bindgen]
pub struct Builder {
    input: Vec<u8>,
    kit: Kit,
    options: Options,
}
#[wasm_bindgen]
impl Builder {
    #[wasm_bindgen(constructor)]
    pub fn new(input: &[u8], kit: &[u8], target: &str, v5_fixes: bool) -> Result<Builder, JsValue> {
        Image::load(input).map_err(error)?;
        let kit = Kit::load(kit, Target::parse(target).map_err(error)?).map_err(error)?;
        Ok(Self {
            input: input.to_vec(),
            kit,
            options: Options { v5_fixes },
        })
    }
    pub fn prepare(&self) -> Result<JsValue, JsValue> {
        let mut files = self.kit.compiler_files();
        files.extend(
            if matches!(self.kit.manifest.target, Target::Macos | Target::Web) {
                crate::llasm::prepare_input(&self.input, self.options)
            } else {
                prepare(&self.input, self.options)
            }
            .map_err(error)?,
        );
        to_js(files)
    }
    pub fn finish(&self, files: JsValue) -> Result<JsValue, JsValue> {
        let files = from_js(files)?;
        to_js(
            if self.kit.manifest.target == Target::Web {
                crate::llasm::finish_web(files, Image::load(&self.input).map_err(error)?.build)
            } else if self.kit.manifest.target == Target::Macos {
                crate::llasm::finish(files, Image::load(&self.input).map_err(error)?.build)
            } else {
                finish(&self.input, files)
            }
            .map_err(error)?,
        )
    }
    /// The web build: [`Builder::finish`] for the web backend. The Mac kit supplies its translator.
    pub fn finish_web(&self, files: JsValue) -> Result<JsValue, JsValue> {
        self.mac()?;
        let build = Image::load(&self.input).map_err(error)?.build;
        to_js(crate::llasm::finish_web(from_js(files)?, build).map_err(error)?)
    }
    /// The LLasm adapter source for the web backend.
    pub fn web_adapter(&self) -> Result<Vec<u8>, JsValue> {
        let source = String::from_utf8(self.asset("llasm.d")?)
            .map_err(|_| error("Invalid LLasm adapter".into()))?;
        Ok(crate::llasm::web_adapter(&source)
            .map_err(error)?
            .into_bytes())
    }
    pub fn tool(&self, name: &str) -> Result<Vec<u8>, JsValue> {
        if !self.kit.manifest.target.tools().contains(&name) {
            return Err(error("Unknown compiler tool".into()));
        }
        self.kit
            .files
            .get(&format!("tools/{name}.wasm"))
            .cloned()
            .ok_or_else(|| error("Missing compiler tool".into()))
    }
    pub fn asset(&self, name: &str) -> Result<Vec<u8>, JsValue> {
        if !matches!(self.kit.manifest.target, Target::Macos | Target::Web) || name != "llasm.d" {
            return Err(error("Unknown compiler asset".into()));
        }
        let source = self
            .kit
            .files
            .get(&format!("tools/{name}"))
            .cloned()
            .ok_or_else(|| error("Missing compiler asset".into()))?;
        if self.kit.manifest.target == Target::Web {
            let source =
                String::from_utf8(source).map_err(|_| error("Invalid LLasm adapter".into()))?;
            Ok(crate::llasm::web_adapter(&source)
                .map_err(error)?
                .into_bytes())
        } else {
            Ok(source)
        }
    }
    fn mac(&self) -> Result<(), JsValue> {
        if self.kit.manifest.target != Target::Macos {
            return Err(error("Expected a Mac kit".into()));
        }
        Ok(())
    }
    pub fn optimization(&self) -> Result<Array, JsValue> {
        self.mac()?;
        Ok(crate::macos::optimization()
            .into_iter()
            .map(JsValue::from)
            .collect())
    }
    pub fn compilation(&self, arch: &str) -> Result<Array, JsValue> {
        if self.kit.manifest.target == Target::Web {
            let exports = self
                .kit
                .files
                .get("support/link/exports.txt")
                .ok_or_else(|| error("Missing browser exports".into()))?;
            return Ok(crate::web::compilation(exports)
                .map_err(error)?
                .into_iter()
                .map(|(tool, args, output)| {
                    let command = command(args, output);
                    command.unshift(&tool.into());
                    JsValue::from(command)
                })
                .collect());
        }
        self.mac()?;
        Ok(crate::macos::compilation(arch)
            .map_err(error)?
            .into_iter()
            .map(|(tool, args, output)| {
                let command = command(args, output);
                command.unshift(&tool.into());
                JsValue::from(command)
            })
            .collect())
    }
    pub fn linker_files(&self, arch: &str) -> Result<JsValue, JsValue> {
        if self.kit.manifest.target == Target::Web {
            return to_js(crate::link::files(&self.kit));
        }
        to_js(crate::macos::linker_files(&self.kit, arch).map_err(error)?)
    }
    pub fn universal(&self, intel: &[u8], arm64: &[u8]) -> Result<Vec<u8>, JsValue> {
        self.mac()?;
        crate::macho::universal(intel, arm64).map_err(error)
    }
    pub fn assembly(&self) -> Array {
        assembly(self.kit.manifest.target)
            .into_iter()
            .map(|(args, output)| JsValue::from(command(args, output)))
            .collect()
    }
    /// LLD arguments, the executable they write and the kit files LLD reads.
    pub fn link(&self) -> Result<Array, JsValue> {
        let inputs = crate::link::files(&self.kit);
        let (args, output) =
            crate::link::command(self.kit.manifest.target, &inputs).map_err(error)?;
        let command = command(args, output);
        command.push(&to_js(inputs)?);
        Ok(command)
    }
    pub fn executable(&self) -> String {
        self.kit.manifest.target.executable().into()
    }
    pub fn package(&self, executable: &[u8]) -> Result<Vec<u8>, JsValue> {
        self.kit.package(executable).map_err(error)
    }
}

#[wasm_bindgen]
pub fn web_llvm(input: &[u8]) -> Result<Vec<u8>, JsValue> {
    crate::web::llvm(input).map_err(error)
}

/// Generate bindings entirely in memory on the player's device.
#[wasm_bindgen]
pub fn web_bindings(input: &[u8]) -> Result<JsValue, JsValue> {
    let mut bindgen = wasm_bindgen_cli_support::Bindgen::new();
    bindgen
        .input_bytes("maiko", input.to_vec())
        .typescript(false);
    bindgen
        .web(true)
        .map_err(|cause| error(cause.to_string()))?;
    let mut output = bindgen
        .generate_output()
        .map_err(|cause| error(format!("{cause:#}")))?;
    if let Some(import) = output
        .wasm()
        .imports
        .iter()
        .find(|import| import.module != "maiko" && import.module != "./maiko_bg.js")
    {
        return Err(error(format!(
            "Unresolved browser runtime import: {}.{}",
            import.module, import.name
        )));
    }
    if output
        .snippets()
        .values()
        .any(|snippets| !snippets.is_empty())
        || !output.local_modules().is_empty()
    {
        return Err(error(
            "The web runtime contains unsupported JavaScript snippets".into(),
        ));
    }
    to_js(Files::from([
        ("maiko.js".into(), output.js().as_bytes().to_vec()),
        ("maiko_bg.wasm".into(), output.wasm_mut().emit_wasm()),
    ]))
}

#[wasm_bindgen]
pub fn validate(input: &[u8]) -> Result<String, JsValue> {
    Image::load(input)
        .map(|image| image.source_hash)
        .map_err(error)
}
