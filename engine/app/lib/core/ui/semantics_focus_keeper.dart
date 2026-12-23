/// Keeps the keyboard in the page when the web engine moves the focused element
/// of the semantics tree (`flt-semantics`).
///
/// With the semantics tree on (a screen reader, `?semantics=1` of Playwright),
/// the focused widget has its own DOM element. When the engine changes the role
/// of an ancestor node, it creates a new element for the ancestor and appends
/// the old children to it. The browser takes the focus off the moved element
/// (`focusout` with no `relatedTarget`), the engine reports «the view lost the
/// focus», and the framework parks the focus at the root scope. The page's keys
/// then do nothing until a click, although the framework had the right widget
/// focused («Журнал змін» and «Закриття періоду» right after opening).
///
/// The same happens to the `input` of a semantic text field: the list opening
/// under a reference field, a choice in it and Enter in «Сума» all move it. The
/// engine then also stops taking the text of the `input` (on its `blur`) and
/// gives the DOM focus to the view: the letters typed after the first one are
/// lost, and Enter takes the match for the first letter («Смак» → «Київська
/// митниця»); after a choice the keys of the form do nothing.
///
/// The engine also takes the focused element out and puts it back when it
/// reorders the children of a node (their order follows the geometry: a message
/// under a field that goes away moves the fields of the other column). Chrome
/// sends no `focusout` then: the focus falls to `body` until the next tree
/// update, and the letters typed meanwhile are lost («Олена КОВАЛЬ» → «Олена
/// КВАЛЬ»). A `MutationObserver` gives the focus back right after such a
/// change.
///
/// When the role of a node changes (a `ListTile` whose `onTap` goes away while
/// an action runs is a button, then a plain node, then a button again; a
/// tappable node that gains or loses children), the engine creates a new
/// element for the node and applies to it only the fields that changed in that
/// update. The identifier (`flt-semantics-identifier`) stays on the old
/// element, and the node lacks it until the page is reloaded (the wizard steps
/// `tab:setup-step-*` after «Далі», «Назад» or a rejected `org.create`; Flutter
/// 3.47.7, `SemanticRole.update` sets the identifier only when it is dirty).
/// The same observer gives the new element the identifier of its node. It also
/// removes from `aria-owns` the ids of overlays gone from the page (the list
/// under a reference cell after a choice; the engine cleans the attribute only
/// when the overlay node stays).
///
/// The engine tells the framework of a DOM `focus` on an element of the tree,
/// including a `focus` it makes itself after the framework has already focused
/// the node. During a frame it does so in a timer that ran up to a second late
/// while keys were typed, and the late «focus» took the focus back from the
/// fields typed into since. The keeper notes such a `focus` that asks for
/// nothing new (on the `input` of a text field the framework already focuses,
/// and every focus it gives back itself), and `FocusActionGuard` drops its
/// action when it comes.
///
/// A route node of the tree that the engine recreates (a dialog over it closed,
/// a page opened beside a panel) focuses the first focusable node inside it
/// unless a node of the same update asks for the focus itself, and the `input`
/// of a semantic text field never asks. The question field of the «Помічник»
/// panel is beside the page, outside its route. So after a dialog opened from
/// it (F2, Ctrl+K, the consent of the administrator) the browser focus goes to
/// «Робочий стіл…» while the framework keeps the field: the text field stops
/// taking the text of its `input`, and after a click into it only the first of
/// quickly typed letters stays. The keeper keeps the `input` active and gives
/// it the focus back while the framework still focuses its field rather than
/// the node that took the focus. It does so only for a move the engine makes
/// inside a frame, while it applies a tree update: a click, the Tab of the
/// browser and a screen reader move the focus between the frames, and their
/// move stays.
///
/// [SemanticsFocusKeeper.install] stops such a `focusout` (and the `blur` of a
/// moved `input`) before the engine sees it and gives the DOM focus back after
/// the move; an `input` gets it only while the framework still focuses its
/// field (the flag `isFocused` of its semantics node). Without the semantics
/// tree (the default) there are no `flt-semantics` elements, and on the desktop
/// build it does nothing.
library;

export 'semantics_focus_keeper_io.dart'
    if (dart.library.js_interop) 'semantics_focus_keeper_web.dart';
