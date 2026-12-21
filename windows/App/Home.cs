using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using uniffi.plaintext_ffi;
using Windows.System;
using static Plaintext.Ui;

namespace Plaintext;

/// <summary>
/// The vaults, in three panes when the window is wide (sidebar: vaults; list; detail), two when it's medium (the
/// sidebar becomes a menu over the list) and one when it's narrow (the detail covers the list, with Back).
/// </summary>
sealed class HomeScreen : IScreen
{
    readonly Model model;
    readonly Grid view = new();
    readonly Border sidebar = new() { Width = 248, Padding = new Thickness(8, 12, 8, 12) };
    readonly Grid listPane = new() { Width = 340 };
    readonly Border detailPane = new();
    readonly ListView sideList = new() { SelectionMode = ListViewSelectionMode.Single };
    readonly ListView list = new() { SelectionMode = ListViewSelectionMode.Extended, CanDragItems = true, Padding = new Thickness(0, 0, 0, 24) };
    readonly AutoSuggestBox search = new() { PlaceholderText = L("Search"), QueryIcon = new SymbolIcon(Symbol.Find), Margin = new Thickness(12, 4, 12, 8) };
    readonly TextBlock listTitle = T(L("All items"), 20, semibold: true, wrap: false);
    readonly DropDownButton vaultMenu = new() { Visibility = Visibility.Collapsed };
    readonly Button vaultMore = Icon(Symbol.More, L("Vault actions"), () => { });
    readonly ProgressRing syncing = new() { IsActive = true, Width = 16, Height = 16, Visibility = Visibility.Collapsed };
    readonly Border listHost = new();
    /// <summary>With several items selected while list and item are one page at a time: how many, and what to do with them.</summary>
    readonly Border manyBar = new() { Padding = new Thickness(16, 8, 8, 12), Visibility = Visibility.Collapsed };

    enum Pane { None, Item, Edit, Settings, Watchtower, Inbox, Sharing, Agents, Many }
    Pane pane;
    ItemRef? selected;
    /// <summary>Several items selected (UI.md "Selecting many"), in the list's order; empty with one or none.</summary>
    List<ItemRef> picked = [];
    /// <summary>The items being dragged from the list, and what the pointer carries (a title, or how many).</summary>
    List<ItemRef>? dragged;
    string draggedCaption = "";
    Editor? editor;
    SettingsPage? settings;
    InboxPage? inbox;
    SharingPage? sharing;
    AgentsPage? agents;
    ItemDetail? detail;
    /// <summary>The item's earlier version open in its place, by when it was saved (a sync can move its index).</summary>
    (ItemRef Item, ulong At)? openVersion;
    /// <summary>The version just closed, whose History row takes the keyboard back; and whether one was just opened.</summary>
    (ItemRef Item, ulong At)? closedVersion;
    bool versionOpened;
    int shownVersion = -1;
    bool shownDark = P.Dark;
    bool narrow, wide;
    bool updatingList;

    public HomeScreen(Model model)
    {
        this.model = model;
        view.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        view.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        view.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(listPane, 1);
        Grid.SetColumn(detailPane, 2);
        view.Children.Add(sidebar);
        view.Children.Add(listPane);
        view.Children.Add(detailPane);
        sidebar.Background = P.Surface;
        listPane.Background = P.Bg;
        detailPane.Background = P.Bg;
        listPane.BorderBrush = P.Line;
        listPane.BorderThickness = new Thickness(1, 0, 1, 0);

        // The list: title (or the vault menu), search, items.
        var add = Icon(Symbol.Add, Lf("New item ({keys})", ("keys", "Ctrl+N")), () => PickKind(), P.Accent);
        listPane.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        listPane.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        listPane.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        listPane.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var header = Spread(Row(8, vaultMenu, listTitle).Also(r => r.VerticalAlignment = VerticalAlignment.Center), syncing, vaultMore, add);
        header.Margin = new Thickness(16, 12, 8, 0);
        listPane.Children.Add(header);
        Grid.SetRow(search, 1);
        listPane.Children.Add(search);
        Grid.SetRow(listHost, 2);
        listPane.Children.Add(listHost);
        Grid.SetRow(manyBar, 3);
        manyBar.BorderBrush = P.Line;
        manyBar.BorderThickness = new Thickness(0, 1, 0, 0);
        listPane.Children.Add(manyBar);
        AutomationProperties.SetName(search, L("Search"));
        AutomationProperties.SetName(list, L("Items"));
        AutomationProperties.SetName(sideList, L("Vaults"));
        search.TextChanged += (_, e) => { if (e.Reason == AutoSuggestionBoxTextChangeReason.UserInput) model.SetQuery(search.Text); };
        // Ctrl+A in the search selects the matches (the list's), not the text typed: on its text box, which takes
        // Ctrl+A for itself before the search box hears it.
        search.Loaded += (_, _) =>
        {
            if (Descendants(search).OfType<TextBox>().FirstOrDefault() is not { } box) return;
            box.AddHandler(UIElement.PreviewKeyDownEvent, new KeyEventHandler((_, e) =>
            {
                if (e.Key == VirtualKey.A && Down(VirtualKey.Control) && !Down(VirtualKey.Shift) && !Down(VirtualKey.Menu) && SelectAll()) e.Handled = true;
            }), true);
        };
        search.KeyDown += (_, e) => { if (e.Key == VirtualKey.Down && list.Items.Count > 0) { list.Focus(FocusState.Keyboard); e.Handled = true; } };
        list.SelectionChanged += (_, e) =>
        {
            if (updatingList) return;
            // Headings and notes aren't items: a range or Ctrl+A leaves them out.
            var notItems = list.Items.OfType<ListViewItem>().Where(i => i.IsSelected && i.Tag is not ItemSummary).ToList();
            if (notItems.Count > 0) Quietly(() => notItems.ForEach(i => i.IsSelected = false));
            // In the list's order. The list may hand over a row or its content (the SwipeControl).
            var chosen = list.SelectedItems.ToHashSet();
            var refs = list.Items.OfType<ListViewItem>().Where(i => i.Tag is ItemSummary && (i.IsSelected || chosen.Contains(i) || chosen.Contains(i.Content)))
                .Select(i => Ref((ItemSummary)i.Tag)).ToList();
            if (refs.Count > 1) PickMany(refs);
            // One page at a time, a click opens the item, but Ctrl or Shift is picking items: the list stays.
            else if (refs.Count == 1 && narrow && (Down(VirtualKey.Control) || Down(VirtualKey.Shift)))
            {
                selected = refs[0];
                pane = Pane.None;
                ShowPane();
                Layout(view.ActualWidth);
            }
            else if (refs.Count == 1) Open(refs[0]);
            // The last one Ctrl+clicked off, one page at a time: nothing stays selected for Ctrl+C to copy unseen.
            else if (narrow && pane == Pane.None) selected = null;
        };
        // Dragged onto a vault in the sidebar: the item, or the selection when it's part of it. Recently Deleted's don't drag.
        list.DragItemsStarting += (_, e) =>
        {
            // The list hands over each row's content (its SwipeControl), which carries the item too.
            var items = e.Items.OfType<FrameworkElement>().Select(i => i.Tag).OfType<ItemSummary>().ToList();
            if (items.Count == 0 || model.Filter is Filter.Trash) { e.Cancel = true; return; }
            dragged = items.Select(Ref).ToList();
            draggedCaption = items.Count == 1 ? Text.Untitled(items[0].Title) : Lf("{n} items", ("n", items.Count));
            e.Data.RequestedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
            e.Data.Properties[DragMark] = true;
        };
        list.DragItemsCompleted += (_, _) => dragged = null;
        sideList.SelectionChanged += (_, _) =>
        {
            if (updatingList || sideList.SelectedItem is not ListViewItem { Tag: Filter f }) return;
            model.SetFilter(f);
        };
        view.SizeChanged += (_, e) => Layout(e.NewSize.Width);
        view.Loaded += (_, _) => search.Focus(FocusState.Programmatic);
        Refresh();
    }

    public UIElement View => view;

    void Layout(double width)
    {
        var was = narrow;
        narrow = width < 720;
        wide = width >= 1080;
        sidebar.Visibility = wide ? Visibility.Visible : Visibility.Collapsed;
        vaultMenu.Visibility = wide ? Visibility.Collapsed : Visibility.Visible;
        listTitle.Visibility = wide ? Visibility.Visible : Visibility.Collapsed;
        // Several selected while one page shows at a time: the list stays, with the bar under it.
        var detailOpen = pane is not (Pane.None or Pane.Many);
        manyBar.Visibility = narrow && pane == Pane.Many ? Visibility.Visible : Visibility.Collapsed;
        listPane.Width = narrow ? double.NaN : 340;
        listPane.Visibility = narrow && detailOpen ? Visibility.Collapsed : Visibility.Visible;
        detailPane.Visibility = narrow && !detailOpen ? Visibility.Collapsed : Visibility.Visible;
        Grid.SetColumnSpan(listPane, narrow ? 2 : 1);
        if (narrow) Grid.SetColumn(detailPane, 1); else Grid.SetColumn(detailPane, 2);
        Grid.SetColumnSpan(detailPane, narrow ? 2 : 1);
        // Back appears in narrow windows. Not on every resize: that would take a page down and up again (an account page
        // reading its devices, the camera on the sign-in step).
        // Widened with an item picked but not opened (Ctrl+click one page at a time): it shows beside the list.
        if (was && !narrow && pane == Pane.None && selected != null) pane = Pane.Item;
        if (narrow != was || detailPane.Child == null) ShowPane();
    }

    /// <summary>Back, in a narrow window, to the list.</summary>
    Button? BackButton() => narrow ? Icon(BackSymbol, L("Back"), () => Close()) : null;

    public void Refresh()
    {
        sidebar.Child = Sidebar();
        BuildVaultMenu();
        listTitle.Text = FilterName(model.Filter);
        vaultMore.Flyout = model.Filter is Filter.Vault fv && model.Vault(fv.Account, fv.Id) is { } shownVault ? Dialogs.VaultActions(model, () => view.XamlRoot, shownVault) : null;
        vaultMore.Visibility = vaultMore.Flyout != null ? Visibility.Visible : Visibility.Collapsed;
        syncing.Visibility = model.Syncing ? Visibility.Visible : Visibility.Collapsed;
        BuildList();
        // A light/dark switch redraws the open item too (its monogram's colors are made for the theme).
        if (model.Version != shownVersion || shownDark != P.Dark)
        {
            shownVersion = model.Version;
            shownDark = P.Dark;
            // An item of a vault that's gone (left, or its account signed out) closes with it.
            if (pane == Pane.Item && selected != null && model.Vault(selected.Account, selected.Vault) == null) { selected = null; pane = Pane.None; ShowPane(); Layout(view.ActualWidth); }
            // An open item is drawn again from Rust; one that's gone closes. The editor keeps what's typed.
            if (pane is Pane.Item or Pane.Watchtower or Pane.Many) ShowPane();
        }
        if (pane == Pane.Settings) settings?.Refresh();
        if (pane == Pane.Inbox) inbox?.Refresh();
        if (pane == Pane.Sharing) sharing?.Refresh();
        if (pane == Pane.Agents) agents?.Refresh();
    }

    string FilterName(Filter f) => f switch
    {
        Filter.Favorites => L("Favorites"),
        Filter.Archive => L("Archive"),
        Filter.Trash => L("Recently Deleted"),
        Filter.Vault v => model.Vault(v.Account, v.Id) is { } x ? Text.VaultName(x.Name) : L("Vault"),
        _ => L("All items"),
    };

    /// <summary>The vault picker: All items, Favorites, each account's vaults, Archive, Recently Deleted.</summary>
    IEnumerable<(Filter? Filter, string Name, string Glyph, string? Detail)> Filters()
    {
        yield return (new Filter.All(), L("All items"), "\uE8D7", null);
        yield return (new Filter.Favorites(), L("Favorites"), "\uE734", null);
        foreach (var a in model.Accounts)
        {
            if (model.Accounts.Length > 1) yield return (null, Text.AccountLabel(a.Server, a.Username), "", null);
            foreach (var v in model.Vaults.Where(v => v.AccountId == a.Id))
                yield return (new Filter.Vault(v.AccountId, v.Id), Text.VaultName(v.Name), v.Members.Length > 1 ? "\uE716" : "\uE72E", v.ItemCount.ToString());
        }
        yield return (new Filter.Archive(), L("Archive"), "\uE7B8", null);
        yield return (new Filter.Trash(), L("Recently Deleted"), "\uE74D", null);
    }

    UIElement Sidebar()
    {
        updatingList = true;
        sideList.Items.Clear();
        foreach (var (f, name, glyph, count) in Filters())
        {
            if (f == null)
            {
                sideList.Items.Add(new ListViewItem { Content = Label(name), IsEnabled = false, MinHeight = 28, Padding = new Thickness(12, 8, 12, 0) });
                continue;
            }
            var row = Spread(Row(12, Glyph(glyph, 16, P.Accent), T(name, 14, wrap: false)), count == null ? null : Muted(count, 12));
            var item = new ListViewItem { Content = row, Tag = f, MinHeight = 40, HorizontalContentAlignment = HorizontalAlignment.Stretch };
            AutomationProperties.SetName(item, name);
            if (f is Filter.Vault fv && model.Vault(fv.Account, fv.Id) is { } v)
            {
                item.ContextFlyout = Dialogs.VaultActions(model, () => view.XamlRoot, v);
                DropTarget(item, v);
            }
            sideList.Items.Add(item);
            if (f == model.Filter) sideList.SelectedItem = item;
        }
        updatingList = false;
        var newVaultRow = NavButton("\uE710", L("New vault"), () => Dialogs.Run(model, () => Dialogs.NewVault(model, view.XamlRoot)));
        // Findings in the warning color (the Inbox's count is news, in the accent), named for what they count.
        var watchRow = NavButton("\uEA18", L("Watchtower"), ShowWatchtower, model.Watch.Length > 0 ? model.Watch.Length.ToString() : null, P.Warn, Lf("{n} items to check", ("n", model.Watch.Length)));
        var inboxCount = model.InboxCount;
        var inboxRow = NavButton("\uE715", L("Inbox"), () => Show(Pane.Inbox), inboxCount > 0 ? inboxCount.ToString() : null);
        var sharingRow = NavButton("\uE716", L("Vaults and sharing"), () => Show(Pane.Sharing));
        var agentsRow = NavButton("\uE99A", L("Agents"), () => Show(Pane.Agents));
        var settingsRow = NavButton("\uE713", L("Settings"), ShowSettings);
        var lockRow = NavButton("\uE72E", Lf("Lock ({keys})", ("keys", "Ctrl+L")), model.Lock);
        var feedbackRow = NavButton("\uED15", L("Feedback"), () => Feedback.Send(model));
        var g = new Grid();
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.Children.Add(Wordmark(22).Also(w => w.Margin = new Thickness(12, 4, 0, 16)));
        Grid.SetRow(sideList, 1);
        g.Children.Add(sideList.Detach());
        var bottom = Col(2, newVaultRow, watchRow, inboxRow, sharingRow, agentsRow, settingsRow, feedbackRow, lockRow);
        Grid.SetRow(bottom, 2);
        g.Children.Add(bottom);
        return g;
    }

    /// <summary>
    /// A sidebar vault takes the dragged items when you can write to it and they aren't all in it already; it lights up
    /// under the pointer.
    /// </summary>
    void DropTarget(ListViewItem item, VaultInfo v)
    {
        bool Takes(DragEventArgs e) => e.DataView.Properties.ContainsKey(DragMark) && dragged is { } d && v.Role is Role r && r != Role.Reader && !d.All(x => x.Vault == v.Id);
        void Light(bool on)
        {
            if (on) item.Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(72, P.Accent.Color.R, P.Accent.Color.G, P.Accent.Color.B));
            else item.ClearValue(Control.BackgroundProperty);
        }
        item.AllowDrop = true;
        item.DragOver += (_, e) =>
        {
            var takes = Takes(e);
            e.AcceptedOperation = takes ? Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move : Windows.ApplicationModel.DataTransfer.DataPackageOperation.None;
            if (takes) e.DragUIOverride.Caption = draggedCaption;
            Light(takes);
        };
        item.DragLeave += (_, _) => Light(false);
        item.Drop += (_, e) =>
        {
            Light(false);
            if (!Takes(e)) return;
            var d = dragged!;
            dragged = null;
            // One item as Move to vault… moves one; several go through the batched move with its progress.
            if (d.Count == 1)
            {
                var r = d[0];
                void Go() => model.Move(r, v, moved => Gone(r, moved));
                if (!AskFirst(r, Go)) Go();
            }
            else Dialogs.Run(model, () => Dialogs.MoveMany(model, view.XamlRoot, d, v));
        };
    }

    /// <summary>Marks the list's own drags, so nothing dragged in from elsewhere is taken for them.</summary>
    const string DragMark = "plaintext-items";

    static bool Down(VirtualKey k) => Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(k).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);

    static IEnumerable<DependencyObject> Descendants(DependencyObject e)
    {
        for (var i = 0; i < Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(e); i++)
        {
            var c = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(e, i);
            yield return c;
            foreach (var d in Descendants(c)) yield return d;
        }
    }

    static Button NavButton(string glyph, string name, Action onClick, string? count = null, Microsoft.UI.Xaml.Media.Brush? countColor = null, string? countName = null)
    {
        var b = new Button
        {
            Content = Spread(Row(12, Glyph(glyph, 16, P.Muted), T(name, 14)), count == null ? null : T(count, 12, countColor ?? P.Accent, semibold: true).Also(t => t.VerticalAlignment = VerticalAlignment.Center)),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
            BorderThickness = new Thickness(0),
            Padding = new Thickness(12, 10, 12, 10),
        };
        AutomationProperties.SetName(b, count == null ? name : $"{name}, {countName ?? count}");
        b.Click += (_, _) => onClick();
        return b;
    }

    void BuildVaultMenu()
    {
        var menu = new MenuFlyout();
        foreach (var (f, name, glyph, count) in Filters())
        {
            if (f == null) { menu.Items.Add(new MenuFlyoutSeparator()); continue; }
            var i = new MenuFlyoutItem { Text = count == null ? name : $"{name} ({count})", Icon = new FontIcon { Glyph = glyph } };
            i.Click += (_, _) => model.SetFilter(f);
            menu.Items.Add(i);
        }
        menu.Items.Add(new MenuFlyoutSeparator());
        var nv = new MenuFlyoutItem { Text = L("New vault…"), Icon = new FontIcon { Glyph = "\uE710" } };
        nv.Click += (_, _) => Dialogs.Run(model, () => Dialogs.NewVault(model, view.XamlRoot));
        menu.Items.Add(nv);
        var into = model.Filter is Filter.Vault iv && model.CanWrite(iv.Account, iv.Id) ? FilterName(iv) : null;
        var im = new MenuFlyoutItem { Text = into == null ? L("Import…") : Lf("Import into {name}…", ("name", into)), Icon = new FontIcon { Glyph = "\uE8B5" } };
        im.Click += (_, _) => Dialogs.Run(model, () => Dialogs.Import(model, view.XamlRoot));
        menu.Items.Add(im);
        var wt = new MenuFlyoutItem { Text = model.Watch.Length > 0 ? $"{L("Watchtower")} ({model.Watch.Length})" : L("Watchtower"), Icon = new FontIcon { Glyph = "\uEA18" } };
        wt.Click += (_, _) => ShowWatchtower();
        menu.Items.Add(wt);
        var unread = model.InboxCount;
        foreach (var (text, glyph, p) in new[] { (unread > 0 ? $"{L("Inbox")} ({unread})" : L("Inbox"), "\uE715", Pane.Inbox), (L("Vaults and sharing"), "\uE716", Pane.Sharing), (L("Agents"), "\uE99A", Pane.Agents) })
        {
            var i = new MenuFlyoutItem { Text = text, Icon = new FontIcon { Glyph = glyph } };
            i.Click += (_, _) => Show(p);
            menu.Items.Add(i);
        }
        var s = new MenuFlyoutItem { Text = L("Settings"), Icon = new FontIcon { Glyph = "\uE713" } };
        s.Click += (_, _) => ShowSettings();
        menu.Items.Add(s);
        var fb = new MenuFlyoutItem { Text = L("Send feedback…"), Icon = new FontIcon { Glyph = "\uED15" } };
        fb.Click += (_, _) => Feedback.Send(model);
        menu.Items.Add(fb);
        var l = new MenuFlyoutItem { Text = L("Lock"), Icon = new FontIcon { Glyph = "\uE72E" } };
        l.Click += (_, _) => model.Lock();
        menu.Items.Add(l);
        vaultMenu.Content = T(FilterName(model.Filter), 18, semibold: true, wrap: false);
        vaultMenu.Flyout = menu;
        AutomationProperties.SetName(vaultMenu, L("Choose vault"));
    }

    void BuildList()
    {
        updatingList = true;
        list.Items.Clear();
        // Recently Deleted's list selects one item at a time, and its items don't drag.
        list.SelectionMode = model.Filter is Filter.Trash ? ListViewSelectionMode.Single : ListViewSelectionMode.Extended;
        list.CanDragItems = model.Filter is not Filter.Trash;
        var items = model.Items;
        // Several selected: the ones still in the list stay (a search or a vault keeps its matches; moved or deleted ones go).
        if (picked.Count > 0)
        {
            var shown = items.Select(Ref).ToHashSet();
            var still = picked.Where(shown.Contains).ToList();
            if (still.Count != picked.Count)
            {
                picked = still.Count > 1 ? still : [];
                if (pane == Pane.Many)
                {
                    // One left opens beside the list; one page at a time, the list stays.
                    if (picked.Count == 0) (selected, pane) = still.Count == 1 ? (still[0], narrow ? Pane.None : Pane.Item) : (null, Pane.None);
                    ShowPane();
                    Layout(view.ActualWidth);
                }
            }
        }
        if (items.Length == 0)
        {
            listHost.Child = EmptyList();
            updatingList = false;
            Reselect();
            return;
        }
        listHost.Child = list;
        var favorites = model.Filter is Filter.Favorites or Filter.Trash || model.Store.SortRecent ? [] : items.Where(i => i.Favorite).ToArray();
        void Section(string name) => list.Items.Add(new ListViewItem { Content = Label(name), IsEnabled = false, MinHeight = 28, Padding = new Thickness(16, 12, 16, 4) });
        if (favorites.Length > 0) Section(L("Favorites"));
        // ponytail: rows are made up front (no virtualization); fine for thousands of items, a data template if more.
        foreach (var s in favorites) list.Items.Add(ItemRow(s));
        if (favorites.Length > 0) Section(L("All items"));
        foreach (var s in items.Where(i => !favorites.Contains(i))) list.Items.Add(ItemRow(s));
        if (model.Filter is Filter.Trash) list.Items.Add(new ListViewItem { Content = Muted(TrashNote, 12), IsEnabled = false, Padding = new Thickness(16) });
        updatingList = false;
        Reselect();
    }

    static ItemRef Ref(ItemSummary s) => new(s.AccountId, s.VaultId, s.Id);

    /// <summary>Changes the list's selection without it opening anything.</summary>
    void Quietly(Action a)
    {
        var was = updatingList;
        updatingList = true;
        try { a(); }
        finally { updatingList = was; }
    }

    /// <summary>Selects in the list what's picked: the several items, or the one open.</summary>
    void Reselect() => Quietly(() =>
    {
        var rows = list.Items.OfType<ListViewItem>().Where(i => i.Tag is ItemSummary);
        if (picked.Count < 2)
        {
            list.SelectedItem = selected == null ? null : rows.FirstOrDefault(i => Is((ItemSummary)i.Tag, selected));
            // Picked but not opened (one page at a time), and gone from the list: nothing stays picked unseen.
            if (list.SelectedItem == null && narrow && pane == Pane.None) selected = null;
            return;
        }
        var set = picked.ToHashSet();
        foreach (var i in list.Items.OfType<ListViewItem>()) i.IsSelected = i.Tag is ItemSummary s && set.Contains(Ref(s));
    });

    /// <summary>Several items selected: the item pane (or, one page at a time, the bar under the list) says how many, with what to do.</summary>
    void PickMany(List<ItemRef> refs)
    {
        // The editor's changes are asked about first; meanwhile the list shows its item alone again.
        if (AskFirst(() => { PickMany(refs); Reselect(); })) { Reselect(); return; }
        picked = refs;
        selected = null;
        editor = null;
        pane = Pane.Many;
        ShowPane();
        Layout(view.ActualWidth);
    }

    /// <summary>Escape: back to one item, the focused one if it's picked (or, one page at a time, to none).</summary>
    void ToOne()
    {
        var keep = FocusManager.GetFocusedElement(view.XamlRoot) is ListViewItem { Tag: ItemSummary s } && picked.Contains(Ref(s)) ? Ref(s) : picked[0];
        picked = [];
        if (narrow) { pane = Pane.None; ShowPane(); Layout(view.ActualWidth); }
        else Open(keep);
        Reselect();
    }

    /// <summary>What can be done to the several items selected: Move to vault…, Delete. Read-only vaults' items can be neither.</summary>
    (Button Move, Button Delete) ManyActions()
    {
        var refs = picked.ToList();
        var any = refs.Any(r => model.CanWrite(r.Account, r.Vault));
        var move = Primary(L("Move to vault…"), () => Dialogs.Run(model, async () =>
        {
            if (await Dialogs.Move(model, view.XamlRoot, refs) is { } to) await Dialogs.MoveMany(model, view.XamlRoot, refs, to);
        }), any);
        var delete = Secondary(L("Delete"), () => model.DeleteMany(refs), any);
        delete.Foreground = P.Danger;
        return (move, delete);
    }

    UIElement ManyView()
    {
        var (move, delete) = ManyActions();
        move.HorizontalAlignment = delete.HorizontalAlignment = HorizontalAlignment.Center;
        move.MinWidth = delete.MinWidth = 140;
        var col = Col(16, Glyph("\uE8B3", 48, P.Line).Also(g => g.HorizontalAlignment = HorizontalAlignment.Center),
            T(Lf("{n} items selected", ("n", picked.Count)), 20, semibold: true).Also(t => t.TextAlignment = TextAlignment.Center),
            Muted(L("Ctrl+click adds or removes an item, and Shift+click selects a range. Escape goes back to one.")).Also(t => t.TextAlignment = TextAlignment.Center),
            Row(10, move, delete).Also(r => r.HorizontalAlignment = HorizontalAlignment.Center));
        col.VerticalAlignment = VerticalAlignment.Center;
        col.MaxWidth = 420;
        col.Margin = new Thickness(24);
        return new Grid { Children = { col } };
    }

    static string TrashNote => L("Deleted items stay here for 30 days, then they're deleted for good.");

    static bool Is(ItemSummary s, ItemRef r) => s.AccountId == r.Account && s.VaultId == r.Vault && s.Id == r.Item;

    UIElement EmptyList()
    {
        string glyph, text;
        UIElement? actions = null;
        if (model.Query.Length == 0 && model.Filter is Filter.All)
        {
            glyph = "\uE8D7";
            text = L("Add your first login, or import from 1Password or Bitwarden.");
            actions = Col(10, Primary(L("Add a login"), () => NewItem("login")), Secondary(L("Import"), () => Dialogs.Run(model, () => Dialogs.Import(model, view.XamlRoot))));
        }
        else if (model.Query.Length == 0 && model.Filter is Filter.Trash) (glyph, text) = ("\uE74D", TrashNote);
        else (glyph, text) = ("\uE721", model.Query.Length == 0 ? L("Nothing here yet.") : Lf("Nothing matches “{query}”.", ("query", model.Query)));
        var col = Col(16, Glyph(glyph, 40, P.Muted).Also(g => g.HorizontalAlignment = HorizontalAlignment.Center),
            T(text, 14, P.Muted).Also(t => t.TextAlignment = TextAlignment.Center), actions);
        col.VerticalAlignment = VerticalAlignment.Center;
        col.Margin = new Thickness(24);
        col.MaxWidth = 280;
        return col;
    }

    /// <summary>A row: its tile, title, secondary line; right-click for the quick actions, a copy button on hover.</summary>
    ListViewItem ItemRow(ItemSummary s)
    {
        var r = new ItemRef(s.AccountId, s.VaultId, s.Id);
        var multi = model.Accounts.Length > 1 || model.Vaults.Length > 1;
        var secondary = model.Filter is Filter.Vault || !multi ? s.Subtitle : string.Join(" · ", new[] { s.Subtitle, s.VaultName.Length > 0 ? Text.VaultName(s.VaultName) : "" }.Where(x => x.Length > 0));
        var title = Row(4, T(Text.Untitled(s.Title), 14, semibold: true, wrap: false),
            s.Favorite ? Glyph("\uE735", 12, new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(255, 0xE0, 0xA8, 0))).Also(g => AutomationProperties.SetName(g, L("Favorite"))) : null);
        var text = Col(2, title, secondary.Length > 0 ? T(secondary, 13, P.Muted, wrap: false) : null);
        text.VerticalAlignment = VerticalAlignment.Center;
        var copy = s.HasPassword ? Icon(Symbol.Copy, L("Copy password"), () => model.CopyField(r, "password"), P.Accent) : null;
        if (copy != null) copy.Opacity = 0;
        var row = Spread(Row(12, Icons.Tile(model, s), text), copy);
        row.Margin = new Thickness(16, 6, 8, 6);
        var item = new ListViewItem { Content = Swipes(s, r, row), Tag = s, MinHeight = 60, HorizontalContentAlignment = HorizontalAlignment.Stretch, Padding = new Thickness(0) };
        AutomationProperties.SetName(item, Text.Untitled(s.Title) + (secondary.Length > 0 ? ", " + secondary : ""));
        if (copy != null)
        {
            item.PointerEntered += (_, _) => copy.Opacity = 1;
            item.PointerExited += (_, _) => copy.Opacity = 0;
            item.GotFocus += (_, _) => copy.Opacity = 1;
            item.LostFocus += (_, _) => copy.Opacity = 0;
        }
        item.ContextFlyout = Actions(s, r);
        // One page at a time, a row picked with Ctrl (so not opened) opens with a plain click, which doesn't change the selection.
        // Not a tap on its copy button.
        item.AddHandler(UIElement.TappedEvent, new TappedEventHandler((_, e) =>
        {
            for (var o = e.OriginalSource as DependencyObject; o != null && o != item; o = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(o))
                if (o is Microsoft.UI.Xaml.Controls.Primitives.ButtonBase) return;
            if (narrow && pane == Pane.None && item.IsSelected && !Down(VirtualKey.Control) && !Down(VirtualKey.Shift)) Open(r);
        }), true);
        return item;
    }

    /// <summary>
    /// A row's swipes on a touch screen: copy password (leading); Favorite, Archive, Delete (trailing), or Restore in
    /// Recently Deleted.
    /// </summary>
    SwipeControl Swipes(ItemSummary s, ItemRef r, UIElement row)
    {
        static SwipeItem Swipe(string text, string glyph, Microsoft.UI.Xaml.Media.Brush color, Action a)
        {
            var i = new SwipeItem { Text = text, IconSource = new FontIconSource { Glyph = glyph }, Background = color, Foreground = P.AccentFg, BehaviorOnInvoked = SwipeBehaviorOnInvoked.Close };
            i.Invoked += (_, _) => a();
            return i;
        }
        var swipe = new SwipeControl { Content = row, Tag = s };
        if (s.HasPassword && s.Trashed == 0)
            swipe.LeftItems = new SwipeItems { Mode = SwipeMode.Execute }.Also(i => i.Add(Swipe(L("Copy password"), "\uE8C8", P.Accent, () => model.CopyField(r, "password"))));
        var writable = model.CanWrite(r.Account, r.Vault);
        var trailing = new SwipeItems { Mode = SwipeMode.Reveal };
        if (s.Trashed > 0)
        {
            if (writable) trailing.Add(Swipe(L("Restore"), "\uE777", P.Accent, () => model.Restore(r)));
        }
        else
        {
            var flagging = model.Running.Contains("flags/" + r.Key);
            if (!flagging) trailing.Add(Swipe(s.Favorite ? L("Remove from Favorites") : L("Add to Favorites"), s.Favorite ? "\uE8D9" : "\uE734", P.Warn, () => model.SetFlags(r, !s.Favorite, s.Archived)));
            if (writable)
            {
                if (!flagging) trailing.Add(Swipe(s.Archived ? L("Unarchive") : L("Archive"), "\uE7B8", P.Muted, () => model.SetFlags(r, s.Favorite, !s.Archived)));
                void Delete() => model.Delete(r, s.Title, () => Gone(r, null));
                trailing.Add(Swipe(L("Delete"), "\uE74D", P.Danger, () => { if (!AskFirst(r, Delete)) Delete(); }));
            }
        }
        if (trailing.Count > 0) swipe.RightItems = trailing;
        return swipe;
    }

    MenuFlyout Actions(ItemSummary s, ItemRef r)
    {
        var m = new MenuFlyout();
        void Add(string text, Action a, string? key = null, bool danger = false, bool enabled = true)
        {
            var i = new MenuFlyoutItem { Text = text, IsEnabled = enabled };
            if (key != null) i.KeyboardAcceleratorTextOverride = key;
            if (danger) i.Foreground = P.Danger;
            i.Click += (_, _) => a();
            m.Items.Add(i);
        }
        if (s.HasUsername) Add(L("Copy username"), () => model.CopyField(r, "username"), "Ctrl+Shift+C");
        if (s.HasPassword) Add(L("Copy password"), () => model.CopyField(r, "password"), "Ctrl+C");
        if (s.HasTotp) Add(L("Copy one-time code"), () => model.CopyField(r, "totp"), "Ctrl+Alt+C");
        if (m.Items.Count > 0) m.Items.Add(new MenuFlyoutSeparator());
        var flagging = model.Running.Contains("flags/" + r.Key);
        if (s.Trashed > 0)
        {
            if (model.CanWrite(r.Account, r.Vault))
            {
                Add(L("Restore"), () => model.Restore(r));
                Add(L("Delete for good"), () => _ = DeleteForGood(s, r), danger: true);
            }
        }
        else
        {
            Add(s.Favorite ? L("Remove from Favorites") : L("Add to Favorites"), () => model.SetFlags(r, !s.Favorite, s.Archived), enabled: !flagging);
            if (model.CanWrite(r.Account, r.Vault))
            {
                Add(s.Archived ? L("Unarchive") : L("Archive"), () => model.SetFlags(r, s.Favorite, !s.Archived), enabled: !flagging);
                Add(L("Edit"), () => Edit(r), "Ctrl+E");
                Add(L("Move to vault…"), () => Dialogs.Run(model, () => Move(r)));
                void Delete() => model.Delete(r, s.Title, () => Gone(r, null));
                Add(L("Delete"), () => { if (!AskFirst(r, Delete)) Delete(); }, danger: true);
            }
        }
        return m;
    }

    public async Task DeleteForGood(ItemSummary s, ItemRef r)
    {
        if (await Confirm(view.XamlRoot, Lf("Delete {title} for good?", ("title", Text.Untitled(s.Title))), L("It's gone from every device, with its attachments and history. This can't be undone."), L("Delete for good")))
        {
            Gone(r, null);
            model.DeleteForGood(r);
        }
    }

    // ----- The detail pane -----

    /// <summary>Leaving the editor with changes asks first; on Discard, <paramref name="then"/> runs again.</summary>
    bool AskFirst(Action then)
    {
        if (pane != Pane.Edit || editor is not { Dirty: true } e) return false;
        _ = e.AskDiscard(() => { editor = null; then(); });
        return true;
    }

    /// <summary>
    /// Moving or deleting the item being edited asks first too; on Discard the item shows, and <paramref name="then"/> runs.
    /// An unchanged editor just closes, so nothing typed while the call runs is dropped unasked.
    /// </summary>
    bool AskFirst(ItemRef r, Action then)
    {
        if (pane != Pane.Edit || editor?.Ref != r) return false;
        if (AskFirst(() => { EditorClosed(null); then(); })) return true;
        EditorClosed(null);
        return false;
    }

    public void Open(ItemRef r)
    {
        if (AskFirst(() => Open(r))) return;
        selected = r;
        pane = Pane.Item;
        detail = null;
        (openVersion, closedVersion) = (null, null);
        ShowPane();
        Layout(view.ActualWidth);
    }

    /// <summary>An earlier version of the open item, read-only in its place.</summary>
    public void OpenVersion(ItemRef r, ulong at)
    {
        if (pane != Pane.Item || selected != r) return;
        (openVersion, closedVersion, versionOpened) = ((r, at), null, true);
        ShowPane();
    }

    /// <summary>Back from an earlier version to the item, where its row has the keyboard.</summary>
    public void CloseVersion()
    {
        if (openVersion == null) return;
        (closedVersion, openVersion) = (openVersion, null);
        ShowPane();
    }

    /// <summary>The version is gone (restored, or dropped by a sync): the item shows as it is.</summary>
    public void VersionGone() => (openVersion, closedVersion) = (null, null);

    public bool TakeVersionOpened() { var o = versionOpened; versionOpened = false; return o; }

    public bool TakeClosedVersion(ItemRef r, ulong at)
    {
        if (closedVersion is not { } c || c.Item != r || c.At != at) return false;
        closedVersion = null;
        return true;
    }

    public void Close()
    {
        if (AskFirst(Close)) return;
        selected = null;
        pane = Pane.None;
        editor = null;
        list.SelectedItem = null;
        ShowPane();
        Layout(view.ActualWidth);
    }

    /// <summary>Edit an item; <paramref name="changed"/> opens it with that already changed (Watchtower's new password).</summary>
    public void Edit(ItemRef r, ItemData? changed = null)
    {
        if (!model.CanWrite(r.Account, r.Vault) || model.Item(r) is not { } data || data.Trashed > 0 || Leaving(r)) return;
        if (AskFirst(() => Edit(r, changed))) return;
        selected = r;
        editor = new Editor(model, this, r.Account, r.Vault, r.Item, changed ?? data, data);
        pane = Pane.Edit;
        ShowPane();
        Layout(view.ActualWidth);
    }

    public void NewItem(string kind)
    {
        if (model.NewItemTarget() is not var (a, v)) { model.Say(L("There's no vault you can add items to yet.")); return; }
        if (AskFirst(() => NewItem(kind))) return;
        var data = Ffi.ItemTemplate(kind);
        if (kind is "login" or "password") data = data with { Password = GenOptions.For(model.Store, GenScope.Item, prefill: true) };
        editor = new Editor(model, this, a, v, null, data);
        pane = Pane.Edit;
        list.SelectedItem = null;
        ShowPane();
        Layout(view.ActualWidth);
    }

    /// <summary>Being deleted or moved: Edit doesn't open it meanwhile, or Gone would drop the changes without asking.</summary>
    public bool Leaving(ItemRef r) => model.Running.Contains("delete/" + r.Key) || model.Running.Contains("move/" + r.Key) || model.InBatch.Contains(r.Key);

    /// <summary>Move to vault; the item stays open where it went. Its editor's changes are asked about once a vault is chosen.</summary>
    public async Task Move(ItemRef r)
    {
        if (await Dialogs.Move(model, view.XamlRoot, r) is not { } to) return;
        void Go() => model.Move(r, to, moved => Gone(r, moved));
        if (!AskFirst(r, Go)) Go();
    }

    /// <summary>
    /// <paramref name="r"/> was deleted, or moved to <paramref name="moved"/>: what was open of it follows (or closes).
    /// A new item being written meanwhile stays, and so does its draft.
    /// </summary>
    public void Gone(ItemRef r, ItemRef? moved)
    {
        // Another page opened meanwhile (Settings, Watchtower, Inbox, Vaults and sharing, Agents): it stays.
        if (selected != r || pane is not (Pane.Item or Pane.Edit)) return;
        if (pane == Pane.Edit && editor?.Ref != r) { selected = moved; return; }
        editor = null;
        if (moved == null) { Close(); return; }
        pane = Pane.Item;
        selected = moved;
        ShowPane();
        BuildList();
        Layout(view.ActualWidth);
    }

    /// <summary>The editor saved or was closed: back to the item (or nothing, for a new one that wasn't saved).</summary>
    public void EditorClosed(ItemRef? saved)
    {
        editor = null;
        if (saved != null) { selected = saved; pane = Pane.Item; BuildList(); }
        else pane = selected != null ? Pane.Item : Pane.None;
        ShowPane();
        Layout(view.ActualWidth);
    }

    void ShowPane()
    {
        if (pane != Pane.Item) openVersion = null;
        // Leaving Settings → Add account mid sign-in (it isn't kept): the sign-in waiting for a security key ends too.
        if ((pane != Pane.Settings || settings == null) && !model.Locked && model.KeyPage != null) model.CancelKeyStep();
        UIElement content = pane switch
        {
            Pane.Item when selected != null => (detail = new ItemDetail(model, this, selected, openVersion is { } v && v.Item == selected ? v.At : null)).View,
            Pane.Edit when editor != null => editor.View,
            Pane.Settings => (settings ??= new SettingsPage(model, this)).View,
            Pane.Watchtower => WatchtowerPage.Build(model, this),
            Pane.Inbox => (inbox ??= new InboxPage(model)).View,
            Pane.Sharing => (sharing ??= new SharingPage(model)).View,
            Pane.Agents => (agents ??= new AgentsPage(model)).View,
            Pane.Many when picked.Count > 1 => ManyView(),
            _ => NothingOpen(),
        };
        // Anything but several selected ends the several, in the list too.
        if (pane != Pane.Many && picked.Count > 0) { picked = []; Reselect(); }
        if (pane == Pane.Many)
        {
            var (move, delete) = ManyActions();
            move.HorizontalAlignment = delete.HorizontalAlignment = HorizontalAlignment.Left;
            manyBar.Child = Col(8, T(Lf("{n} items selected", ("n", picked.Count)), 14, semibold: true), Row(8, move, delete));
        }
        content.Detach(); // the settings page and the editor are kept across layouts
        // An earlier version has its own back arrow, to the item: no second one to the list.
        var back = VersionOpen ? null : BackButton();
        if (back == null || pane is Pane.None or Pane.Many) { detailPane.Child = content; return; }
        var g = new Grid();
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        back.HorizontalAlignment = HorizontalAlignment.Left;
        back.Margin = new Thickness(8, 8, 0, 0);
        g.Children.Add(back);
        Grid.SetRow((FrameworkElement)content, 1);
        g.Children.Add(content);
        detailPane.Child = g;
    }

    UIElement NothingOpen() => new Grid
    {
        Children = { Col(12, Glyph("\uE8D7", 48, P.Line).Also(g => g.HorizontalAlignment = HorizontalAlignment.Center), Muted(L("Pick an item to see it here.")).Also(t => t.HorizontalAlignment = HorizontalAlignment.Center)).Also(c => c.VerticalAlignment = VerticalAlignment.Center) },
    };

    public void ShowSettings()
    {
        if (AskFirst(ShowSettings)) return;
        pane = Pane.Settings;
        settings = null;
        ShowPane();
        Layout(view.ActualWidth);
    }

    public void ShowWatchtower()
    {
        if (AskFirst(ShowWatchtower)) return;
        selected = null;
        list.SelectedItem = null;
        pane = Pane.Watchtower;
        // Turned on earlier (a lock forgets what it found): check again.
        if (model.Store.BreachCheck && !model.BreachChecked) model.CheckBreaches();
        ShowPane();
        Layout(view.ActualWidth);
    }

    /// <summary>The Inbox, Vaults and sharing, or Agents, in the detail pane, opened afresh. No item stays selected, so Ctrl+C copies nothing hidden.</summary>
    void Show(Pane p)
    {
        if (AskFirst(() => Show(p))) return;
        selected = null;
        editor = null;
        list.SelectedItem = null;
        (inbox, sharing, agents) = (null, null, null);
        pane = p;
        ShowPane();
        Layout(view.ActualWidth);
    }

    /// <summary>New item: a grid of kinds, Login first.</summary>
    void PickKind()
    {
        if (model.Accounts.Length == 0) return;
        var grid = new GridView { SelectionMode = ListViewSelectionMode.None, IsItemClickEnabled = true, MaxWidth = 420 };
        foreach (var k in Ffi.ItemKinds())
        {
            var tile = Col(6, Glyph(KindGlyph(k.Id), 22, P.Accent).Also(g => g.HorizontalAlignment = HorizontalAlignment.Center),
                T(Lookup(k.Name), 12, wrap: true).Also(t => { t.TextAlignment = TextAlignment.Center; t.MaxLines = 2; }));
            tile.Width = 92;
            tile.Padding = new Thickness(4, 12, 4, 12);
            tile.Tag = k.Id;
            var item = new GridViewItem { Content = tile, Tag = k.Id };
            AutomationProperties.SetName(item, Lookup(k.Name));
            grid.Items.Add(item);
        }
        var flyout = new Flyout { Content = Col(8, T(L("New item"), 18, semibold: true), grid) };
        grid.ItemClick += (_, e) => { flyout.Hide(); if (e.ClickedItem is FrameworkElement { Tag: string kind }) NewItem(kind); };
        flyout.ShowAt(listTitle.Visibility == Visibility.Visible ? listTitle : vaultMenu);
        grid.Loaded += (_, _) => (grid.ContainerFromIndex(0) as GridViewItem)?.Focus(FocusState.Programmatic);
    }

    /// <summary>One consistent icon per item kind (Segoe Fluent Icons).</summary>
    public static string KindGlyph(string kind) => kind switch
    {
        "login" => "\uE774",
        "password" => "\uE8D7",
        "note" => "\uE70B",
        "card" => "\uE8C7",
        "identity" => "\uE77B",
        "document" => "\uE8A5",
        "ssh_key" => "\uE756",
        "api_credential" => "\uE943",
        "bank" => "\uE825",
        "database" => "\uE1D3",
        "server" => "\uE968",
        "wifi" => "\uE701",
        "passport" => "\uE709",
        "driver_license" => "\uE804",
        "membership" => "\uE8EC",
        "crypto_wallet" => "\uE8C7",
        "software_license" => "\uE83D",
        _ => "\uE8D7",
    };

    // ----- Shortcuts: Ctrl in place of the Mac's ⌘ -----

    public bool Shortcut(VirtualKey key, VirtualKeyModifiers mods)
    {
        if (pane == Pane.Edit && editor != null && editor.Shortcut(key, mods)) return true;
        var ctrl = mods.HasFlag(VirtualKeyModifiers.Control);
        var shift = mods.HasFlag(VirtualKeyModifiers.Shift);
        var alt = mods.HasFlag(VirtualKeyModifiers.Menu);
        var current = selected != null ? model.Summary(selected) : null;
        switch (key)
        {
            case VirtualKey.F when ctrl:
                search.Focus(FocusState.Keyboard);
                return true;
            case VirtualKey.N when ctrl:
                PickKind();
                return true;
            case VirtualKey.I when ctrl && !alt && !shift:
                Show(Pane.Inbox);
                return true;
            case VirtualKey.L when ctrl && !alt: // AltGr+L types ł on Polish keyboards
                model.Lock();
                return true;
            case VirtualKey.F5:
            case VirtualKey.R when ctrl && !alt:
                model.SyncAll(asked: true);
                return true;
            case VirtualKey.E when ctrl && current != null:
                Edit(selected!);
                return true;
            // With an earlier version open, the copy shortcuts copy from it.
            case VirtualKey.C when ctrl && shift && !alt && current != null: // AltGr+Shift+C types a letter
                CopyShown("username");
                return true;
            // Not in a text field: AltGr is Ctrl+Alt, and AltGr+C types a letter on some keyboards (ć in Polish).
            case VirtualKey.C when ctrl && alt && (VersionOpen ? detail?.Shown is { Totp.Length: > 0 } : current is { HasTotp: true }) && !InTextField():
                CopyShown("totp");
                return true;
            // Ctrl+C copies the selected item's password unless text is selected in a field (that copy already ran).
            case VirtualKey.C when ctrl && !shift && !alt && current != null && !InTextField():
                CopyShown("password");
                return true;
            case VirtualKey.Escape when VersionOpen && !ctrl && !shift && !alt:
                CloseVersion();
                return true;
            // Every item the list shows (after a search, the matches), unless the keys go to a text field.
            case VirtualKey.A when ctrl && !shift && !alt && !InTextField() && SelectAll():
                return true;
            // Escape anywhere in the window goes back to one item.
            case VirtualKey.Escape when pane == Pane.Many && picked.Count > 1:
                ToOne();
                return true;
            case VirtualKey.Escape when narrow && pane != Pane.None && pane != Pane.Edit:
                Close();
                return true;
        }
        return false;
    }

    /// <summary>An earlier version of the open item is on screen in its place.</summary>
    bool VersionOpen => pane == Pane.Item && openVersion is { } o && o.Item == selected;

    /// <summary>Copy a field of what's on screen: the earlier version (nothing when it can't be read), or the item.</summary>
    void CopyShown(string which)
    {
        if (!VersionOpen) model.CopyField(selected!, which);
        else if (detail?.Shown is { } v) model.CopyField(v, which);
    }

    /// <summary>Ctrl+A: every item the list shows, when it shows and takes several.</summary>
    bool SelectAll()
    {
        if (list.SelectionMode != ListViewSelectionMode.Extended || listHost.Child != list || listPane.Visibility != Visibility.Visible) return false;
        list.SelectAll();
        return true;
    }

    bool InTextField() => FocusManager.GetFocusedElement(view.XamlRoot) is TextBox or PasswordBox or AutoSuggestBox or RichEditBox;
}
