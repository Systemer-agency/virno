//! Help pages that a module brings with it, served by the program from the module rather than from
//! `engine/docs/help/` of the open build. A module registers a page with
//! [`crate::app::ModuleBuilder::help_page`]; the composition root registers a page for a part of
//! the build that is not a module (a channel of another edition) with
//! [`crate::app::AppBuilder::help_page`]. The server lists them next to the documentation pages
//! (`server::help`). Registering an address twice fails the build.
//!
//! Besides pages, a module may bring a whole help **part** ([`HelpPart`],
//! [`crate::app::ModuleBuilder::help_part`]). Enterprise's book of accounting rules is one: a tree
//! of pages too numerous and too large to copy into the application, which the part reads when the
//! help asks for a page. The open build has no part other than «Можливості програми»
//! (`engine/docs/help/` and the module pages).

/// A page of help of a module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpPage {
    /// The module that brought the page.
    pub module: String,
    /// Its address (`projects-result`): latin letters, digits and dashes.
    pub slug: String,
    pub title: String,
    /// Markdown, with the blocks «Як перевірити результат» and «Обмеження».
    pub markdown: String,
}

/// The module help pages of the build, in registration order (an application slot).
#[derive(Debug, Default)]
pub(crate) struct HelpPages(pub(crate) Vec<HelpPage>);

/// A whole help part that a module brings ([`crate::app::ModuleBuilder::help_part`]): its pages,
/// their tree and their text. The server lists its pages next to «Можливості програми», and serves
/// and searches them under the part's code (`help.page.list {part}`).
// surface: a part of the help a module of another edition brings whole (the book of accounting
// rules of Enterprise)
pub trait HelpPart: Send + Sync {
    /// The code of the part in the API (`BOOK`).
    fn code(&self) -> &'static str;
    /// Prepares the part for the application (such as the names of the codes that its text shows).
    /// Called once per process before a page of the part is read; the first call wins.
    fn prepare(&self, app: &crate::app::App);
    /// The part's pages in table of contents order; read once per process.
    fn pages(&self) -> Vec<PartPage>;
    /// The Markdown of page `id` as the program serves it (without repository-only content); `None`
    /// if there is no such page.
    fn markdown(&self, id: &str) -> Option<String>;
}

/// A page of a [`HelpPart`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartPage {
    /// The page address in the help (`book/trade/trade-1`), unique across all help pages.
    pub id: String,
    pub title: String,
    /// The parent page; `None` for the first page of the part.
    pub parent: Option<String>,
    /// A part of a long page: its number and how many parts there are (`(1, 6)`).
    pub part_of: Option<(u32, u32)>,
}

/// The module help parts, `(module, part)`, in registration order (an application slot).
#[derive(Default)]
pub(crate) struct HelpParts(pub(crate) Vec<(String, &'static dyn HelpPart)>);

impl crate::app::ModuleBuilder<'_> {
    /// Registers a help page of the module, served from the module itself.
    // surface: a page of help a module brings with itself, served by the program
    // from the module instead of engine/docs/help/
    pub fn help_page(&mut self, slug: &str, title: &str, markdown: &str) -> &mut Self {
        let module = self.id().as_str().to_string();
        self.app().help_page(&module, slug, title, markdown);
        self
    }
}

impl crate::app::AppBuilder {
    /// Registers a help page of `module` from the composition root: a part of the build that is not
    /// a module (a channel of another edition, `server::Composition::with_help_page`) brings its
    /// page as a module does ([`crate::app::ModuleBuilder::help_page`]).
    // surface: the help of a channel of the Enterprise edition, served by the program as the pages
    // of the modules are
    pub fn help_page(
        &mut self,
        module: &str,
        slug: &str,
        title: &str,
        markdown: &str,
    ) -> &mut Self {
        let taken = self
            .slot_mut::<HelpPages>()
            .0
            .iter()
            .any(|p| p.slug == slug);
        if taken {
            self.errors.push(format!(
                "модуль «{module}»: сторінку довідки «{slug}» оголошено двічі"
            ));
        } else {
            self.slot_mut::<HelpPages>().0.push(HelpPage {
                module: module.to_string(),
                slug: slug.to_string(),
                title: title.to_string(),
                markdown: markdown.to_string(),
            });
        }
        self
    }
}

impl crate::app::ModuleBuilder<'_> {
    /// A part of the help the module brings whole ([`HelpPart`]); a code of a part taken twice
    /// fails the build.
    // surface: a help part of a module of another edition
    pub fn help_part(&mut self, part: &'static dyn HelpPart) -> &mut Self {
        let module = self.id().as_str().to_string();
        let app = self.app();
        let taken = app
            .slot_mut::<HelpParts>()
            .0
            .iter()
            .any(|(_, p)| p.code() == part.code());
        if taken {
            app.errors.push(format!(
                "модуль «{module}»: частину довідки «{}» оголошено двічі",
                part.code()
            ));
        } else {
            app.slot_mut::<HelpParts>().0.push((module, part));
        }
        self
    }
}

impl crate::app::App {
    /// The parts of the help the modules of the build brought ([`HelpPart`]), `(module, part)`
    /// in registration order; none in the open build.
    // surface: the module help parts, for the help server
    pub fn module_help_parts(&self) -> Vec<(&str, &'static dyn HelpPart)> {
        self.slot::<HelpParts>()
            .into_iter()
            .flat_map(|p| p.0.iter().map(|(m, part)| (m.as_str(), *part)))
            .collect()
    }

    /// The pages of help the modules of the build brought ([`HelpPage`]), in registration order.
    // surface: the pages of help of the modules, for the server of the help
    pub fn module_help_pages(&self) -> &[HelpPage] {
        // saturate: empty if no module in the build brought a page
        self.slot::<HelpPages>().map_or(&[], |p| p.0.as_slice())
    }
}
