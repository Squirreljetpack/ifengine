use std::collections::{HashMap, HashSet};

use crate::core::{Page, PageHandle, PageId, Response};
use crate::core::{PageKey, game_state::GameState};
use crate::view::View;
use crate::{Action, Actions, GameError};

/// Used to manage custom state
pub type StringMap = HashMap<String, String>;
/// Stores tags (See [`PageState`](crate::core::PageState))
pub type GameTags = HashSet<PageId>; // just want the Arc<str>

pub trait GameContext: Default + Clone + std::fmt::Debug + 'static {}
impl<T> GameContext for T where T: Default + Clone + std::fmt::Debug + 'static {}

/// The core ifengine game object
#[derive(Debug, Clone)]
#[cfg_attr(
    all(feature = "serde", feature = "registry"),
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct GameInner {
    pub state: GameState,
    pub(crate) pages: PageStack,
    /// Whether the page call in progress (and the view it produced) starts a new page entry.
    fresh: bool,
    /// Whether the next page call starts a new page entry. Set by every transition and consumed
    /// by [`Game::view`] so page functions observe their own entry, not the previous render's.
    #[cfg_attr(all(feature = "serde", feature = "registry"), serde(default))]
    pending_fresh: bool,
    pub(crate) last_id: PageId,
    pub(crate) iterations: usize, // todo
}

/// Wraps [`GameInner`] with a customizable context used to represent game-specific state.
///
/// The context is exposed to your [pages](crate::core::Page), allowing you to interact with your game state within them.
///
/// # Rendering and Processing Views
/// To render the current page, call [`Game::view`] to evaluate the active page and obtain a [`View`].
/// You can then iterate over its [`Object`](crate::view::Object) elements (either by iterating over `&view`
/// or accessing `view.inner` directly) to feed them into your UI framework.
///
/// # Example
/// ```rust,ignore
/// use ifengine::{Game, view::{Object, View}};
/// use story::chap1;
///
/// let mut game = ifengine::Game!(chap1::p1);
///
/// // Obtain the current page view:
/// let view: View = game.view().expect("failed to render view");
/// println!("Active page: {}", view.pageid.0);
///
/// // Iterate over the view elements directly:
/// for object in &view {
///     match object {
///         Object::Paragraph(line, _) => {
///             println!("{}", line.text());
///         }
///         Object::Choice(key, choices) => {
///             for (index, line) in choices {
///                 println!("Choice [{index}]: {}", line.text());
///             }
///         }
///         Object::Heading(span, level) => {
///             println!("<h{level}>{}</h{level}>", span.content);
///         }
///         _ => {}
///     }
/// }
/// ```
#[derive(Debug, Clone)]
#[cfg_attr(
    all(feature = "serde", feature = "registry"),
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Game<C = StringMap> {
    pub inner: GameInner,
    pub context: C,
    pub tags: GameTags,
    pub(crate) simulating: bool,
    #[cfg_attr(all(feature = "serde", feature = "registry"), serde(default))]
    pub pre_embed: Option<PageHandle>,
    #[cfg_attr(all(feature = "serde", feature = "registry"), serde(default))]
    pub post_embed: Option<PageHandle>,
}

impl<C: GameContext> Game<C> {
    pub fn new_with_page(
        page_name: impl Into<PageId>,
        page: Page<C>,
    ) -> Self {
        let last_id = page_name.into();
        let widget = PageHandle::new(last_id.clone(), page);

        let inner = GameInner {
            state: GameState::new(),
            pages: PageStack::new_with_page(widget),
            fresh: true,
            pending_fresh: true,
            last_id,
            iterations: 0,
        };

        Self {
            context: Default::default(),
            tags: Default::default(),
            inner,
            simulating: false,
            pre_embed: None,
            post_embed: None,
        }
    }

    /// Starts the game over at `page`, dropping all progress, visited pages, tags and
    /// iteration counters.
    ///
    /// The context, simulation flag and the embed hooks
    /// ([`pre_embed`](Self::pre_embed), [`post_embed`](Self::post_embed)) are kept.
    pub fn start_at(
        &mut self,
        id: impl Into<PageId>,
        page: Page<C>,
    ) {
        self.inner = Self::new_with_page(id, page).inner;
        self.tags.clear();
    }

    pub fn set_pre_embed(
        &mut self,
        page: Page<C>,
    ) -> &mut Self {
        let id = crate::core::resolve_page_id(page).unwrap_or("").into();
        self.pre_embed = Some(PageHandle::new(id, page));
        self
    }

    pub fn set_post_embed(
        &mut self,
        page: Page<C>,
    ) -> &mut Self {
        let id = crate::core::resolve_page_id(page).unwrap_or("").into();
        self.post_embed = Some(PageHandle::new(id, page));
        self
    }

    pub fn simulating(&self) -> bool {
        self.simulating
    }

    /// Creates a transient [`Game`] instance used for temporary execution during sub-page embedding.
    pub fn new_transient(
        context: C,
        tags: GameTags,
        simulating: bool,
        fresh: bool,
    ) -> Self {
        Self {
            context,
            tags,
            inner: GameInner::new_transient(fresh),
            simulating,
            pre_embed: None,
            post_embed: None,
        }
    }

    /// Creates a transient [`Game`] instance sharing a
    /// [`PageMap`](crate::core::game_state::PageMap) with its caller.
    pub fn new_transient_with_map(
        shared: crate::core::game_state::PageMap,
        parent_id: PageId,
        context: C,
        tags: GameTags,
        simulating: bool,
        fresh: bool,
    ) -> Self {
        Self {
            context,
            tags,
            inner: GameInner::new_transient_with_map(shared, parent_id, fresh),
            simulating,
            pre_embed: None,
            post_embed: None,
        }
    }

    /// Resolves the page identifier.
    pub fn page_id(
        &self,
        fallback: impl Into<PageId>,
    ) -> PageId {
        self.inner.page_id(fallback)
    }

    /// Calls the active [page](PageHandle) in a loop, until a [`View`] is produced.
    ///
    /// Every transition starts a new page entry, including a switch into the page
    /// that is already active; the following page call observes
    /// [`PageState::fresh`](crate::core::PageState::fresh) as `true`.
    pub fn view(&mut self) -> Result<View, GameError> {
        let Some(mut page) = self.pages.current() else {
            return Err(GameError::NoPage);
        };

        if page.id.is_empty() {
            self.pages.pop(); // drop the initial page for the next rendered and (possibly same) page. In particular, it will have the fully resolved name, (while i.e. the pagehandles produced by link! in handle_action don't).
        }

        let view = loop {
            self.fresh = std::mem::take(&mut self.pending_fresh);
            let r = page.call(self);
            match r {
                Response::View(view) => {
                    page.id = view.pageid.clone(); // id the page by the fully resolved name
                    if self.fresh {
                        self.iterations += 1;
                        self.last_id = page.id.clone()
                    }

                    self.tags.insert(page.id.clone()); // record the canonical id as visited

                    self.pages.push(page)?; // only rendered pages get added to history

                    break view;
                }
                Response::Switch(next) => {
                    self.pending_fresh = true;
                    page = next;
                }
                Response::Back(n) => {
                    self.pending_fresh = true;
                    page = self.pages.pop_n(n)?;
                }
                Response::Tunnel(next) => {
                    self.pending_fresh = true;
                    self.pages.adv_stack();
                    page = next;
                }
                Response::Exit => {
                    self.pending_fresh = true;
                    self.pages.pop_stack().ok_or(GameError::End)?;
                    page = self.pages.current().ok_or(GameError::NoPage)?;
                }
                Response::End => return Err(GameError::End),
            }
        };

        Ok(view)
    }

    pub fn id(&self) -> Option<PageId> {
        let mut test = self.clone();

        let Response::View(view) = self.pages.current()?.call(&mut test) else {
            return None;
        };

        Some(view.pageid)
    }
}

impl GameInner {
    /// Creates a transient empty [`GameInner`] instance.
    pub fn new_transient(fresh: bool) -> Self {
        Self {
            state: GameState::new(),
            pages: PageStack::default(),
            fresh,
            pending_fresh: fresh,
            last_id: "".into(),
            iterations: 0,
        }
    }

    /// Creates a transient [`GameInner`] sharing a
    /// [`PageMap`](crate::core::game_state::PageMap) with its caller.
    pub fn new_transient_with_map(
        shared: crate::core::game_state::PageMap,
        parent_id: PageId,
        fresh: bool,
    ) -> Self {
        Self {
            state: GameState::new_with_shared(shared),
            pages: PageStack::default(),
            fresh,
            pending_fresh: fresh,
            last_id: parent_id,
            iterations: 0,
        }
    }

    /// Resolves the page identifier.
    pub fn page_id(
        &self,
        fallback: impl Into<PageId>,
    ) -> PageId {
        fallback.into()
    }

    // --------------- action handling -----------------------
    pub fn handle_choice(
        &mut self,
        key: PageKey,
        index: u8,
    ) {
        self.state.set_bit(&self.last_id, key, index)
    }

    pub fn handle_action(
        &mut self,
        actions: impl Into<Actions>,
    ) -> Result<(), GameError> {
        for action in actions.into() {
            match action {
                Action::None => {}
                Action::SetBit(k, v) => {
                    self.state.set_bit(&self.last_id, k, v);
                }
                Action::Set(k, v) => {
                    self.state.insert(&self.last_id, k, v);
                }
                Action::SetDirty(k, expected) => {
                    self.state.set_dirty(&self.last_id, k, expected);
                }
                Action::Inc(k) => {
                    self.state.inc(&self.last_id, k);
                }
                Action::Reset(k) => {
                    self.state.remove(&self.last_id, k);
                }
                Action::Next(mut page) => {
                    page.id = "".into(); // Only rendered pages go into history + this is not the full name
                    if let Some(last) = self.pages.current()
                        && last.id.is_empty()
                    {
                        self.pages.pop();
                    }
                    self.pages.push(page)?;
                    self.pending_fresh = true;
                }
                Action::Back(n) => {
                    self.pages.pop_n(n)?;
                    self.pending_fresh = true;
                }
                Action::Tunnel(mut page) => {
                    self.pages.adv_stack();
                    page.id = "".into(); // Only rendered pages go into history + this is not the full name
                    self.pages.push(page)?;
                    self.pending_fresh = true;
                }
                Action::Exit => {
                    self.pages.pop_stack().ok_or(GameError::End)?;
                    self.pending_fresh = true;
                }
            }
        }
        Ok(())
    }

    /// Whether the last call to view changed the page
    pub fn fresh(&self) -> bool {
        self.fresh
    }

    /// Number of times [`Game::view`] has returned a fresh page.
    pub fn iterations(&self) -> usize {
        self.iterations
    }
    pub fn page_depth(&self) -> usize {
        self.pages.0.last().map(|x| x.len()).unwrap_or_default()
    }

    /// The identifier of the active page.
    pub fn pageid(&self) -> &PageId {
        &self.last_id
    }
}

/// Instantiate a [`Game`] from a function decorated with `#[ifview]`.
///
/// # Example
/// ```rust,ignore
/// use story::chap1;
///
/// pub type Game = ifengine::Game<State>;
/// pub fn new() -> Game {
///     ifengine::Game!(chap1::p1)
/// }
/// ```
#[macro_export]
macro_rules! Game {
    ($f:path) => {
        $crate::core::Game::new_with_page("", $f)
    };
}

// -------------- Page Stack -----------------

/// The struct representing game history.
/// Each tunnel is a seperate stack.
#[derive(Default, Debug, Clone)]
pub struct PageStack(Vec<Vec<PageHandle>>);

impl PageStack {
    pub fn new_with_page(page: PageHandle) -> Self {
        Self(vec![vec![page]])
    }

    pub fn current(&self) -> Option<PageHandle> {
        self.0.last()?.last().cloned()
    }

    pub fn current_mut(&mut self) -> Option<&mut PageHandle> {
        self.0.last_mut()?.last_mut()
    }

    pub fn push(
        &mut self,
        page: PageHandle,
    ) -> Result<(), GameError> {
        let stack = self.0.last_mut().ok_or(GameError::NoStack)?;

        let fresh = match stack.last() {
            Some(last) => last.id != page.id,
            None => true,
        };

        if fresh {
            stack.push(page);
        }

        Ok(())
    }

    pub fn clear(&mut self) {
        let Some(stack) = self.0.last_mut() else {
            return;
        };
        stack.clear();
    }

    pub fn len(&self) -> usize {
        let Some(stack) = self.0.last() else {
            return 0;
        };
        stack.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn pop(&mut self) -> Option<PageHandle> {
        self.0.last_mut()?.pop()
    }

    /// Errors on n == 0
    pub fn pop_n(
        &mut self,
        n: usize,
    ) -> Result<PageHandle, GameError> {
        let stack = self.0.last_mut().ok_or(GameError::NoStack)?;

        if n < stack.len() && n > 0 {
            stack.truncate(stack.len() - n);
            stack.last().cloned().ok_or(GameError::NoPage)
        } else {
            Err(GameError::NoPage)
        }
    }

    // ------------------------------
    // Stack frame management
    // ------------------------------

    pub fn adv_stack(&mut self) {
        self.0.push(vec![]);
    }

    pub fn pop_stack(&mut self) -> Option<Vec<PageHandle>> {
        self.0.pop()
    }
}

#[cfg(all(feature = "serde", feature = "registry"))]
impl serde::Serialize for PageStack {
    fn serialize<S>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeSeq;
        let mut outer = serializer.serialize_seq(Some(self.0.len()))?;
        for inner in &self.0 {
            let ids: Vec<&PageId> = inner.iter().map(|h| &h.id).collect();
            outer.serialize_element(&ids)?;
        }
        outer.end()
    }
}

#[cfg(all(feature = "serde", feature = "registry"))]
impl<'de> serde::Deserialize<'de> for PageStack {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let id_stacks: Vec<Vec<PageId>> = Vec::deserialize(deserializer)?;
        let mut stacks = Vec::with_capacity(id_stacks.len());
        for id_stack in id_stacks {
            let mut stack = Vec::with_capacity(id_stack.len());
            for id in id_stack {
                if id.is_empty() {
                    continue;
                }
                if let Some(handle) = crate::core::resolve_page(&id) {
                    stack.push(handle);
                } else {
                    return Err(serde::de::Error::custom(format!(
                        "Failed to resolve page in PageStack: '{id}'"
                    )));
                }
            }
            stacks.push(stack);
        }
        Ok(PageStack(stacks))
    }
}

// ----------------------- BOILERPLATE ---------------------------------------------------
// impl Game {
//     pub fn test_1() -> Self {
//         // note: put the parameter explicitly
//         let initial_widget = |_app: &mut Game| {
//             let mut view = View::default();
//             view.inner
//                 .push(Object::Paragraph(Line::from_iter(["text1", "text2"])));
//             view.inner.push(Object::Heading("text1".into(), 3));
//             view.inner
//                 .push(Object::Paragraph(Line::from_iter(["text1", "text2"])));

//             view.inner.push(Object::Break);

//             view.inner.push(Object::Choice(32, vec![]));
//             view.inner.push(Object::Image(Image::new_url("https://upload.wikimedia.org/wikipedia/commons/thumb/b/b6/SIPI_Jelly_Beans_4.1.07.tiff/lossy-page1-256px-SIPI_Jelly_Beans_4.1.07.tiff.jpg".to_string())));
//             Response::View(view)
//         };
//         Game::new_with_page("name".into(), initial_widget)
//     }
// }

impl<C: GameContext> std::ops::Deref for Game<C> {
    type Target = GameInner;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<C: GameContext> std::ops::DerefMut for Game<C> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}
