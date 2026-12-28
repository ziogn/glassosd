/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
import QtQuick
import QtQuick.Window
import QtQuick.Effects
import org.glassosd.ui

/*
    Rounded, blurred background shared by every surface.

    The blur region is handed to KWin in *logical* pixels, matching what
    KWindowEffects::enableBlurBehind() documents. At this machine's 1.75 scale,
    passing device pixels is the classic way to end up with a blur that is
    offset and clipped against the panel it is meant to sit under.
*/
Rectangle {
    id: root

    /* Fall back to a near-opaque background when KWin's blur effect is off,
       rather than showing a washed-out translucent panel over the wallpaper. */
    /* Surfaces that carry reading material override this with cardBackground. */
    /* Apple's rule, and the one we had been breaking: Liquid Glass belongs to
       the navigation layer that floats *above* content, never to content
       itself — lists, cards and tables stay solid — and there should be only
       one primary glass sheet per view.

       We had four-plus glass cards stacked in one window. That is what made
       text behind them readable through the surface, wrecked icon contrast,
       and stopped it reading as glass at all. Cards are solid now; glass is
       reserved for floating sheets (the OSD, and the history panel itself). */
    property bool glass: false
    property color surfaceColor: Style.background

    /* Off by default: a shadow needs padding around the item to render into,
       so only surfaces whose window provides that room switch it on. */
    property bool shadow: false
    /* Newer themes can request an inset shadow (the pressed state of the soft
       theme). The renderer is a set of inner edge gradients; old themes never
       set pressed, so nothing changes for them. */
    property bool pressed: false

    /* Legacy themes keep the single MultiEffect shadow path; a theme that
       supplies an explicit shadow.layers list gets those drawn as blurred
       rounded silhouettes behind the surface instead. */
    readonly property bool layeredShadow: Style.shadowLayers.length > 0
    /* A pressed surface with inset layers swaps its outer elevation for the
       inset shading instead of stacking both. Legacy themes have no pressed
       layers, so insetPressed is false for them. */
    readonly property bool insetPressed: pressed && Style.pressedShadowLayers.length > 0
    layer.enabled: shadow && !layeredShadow && !insetPressed
    layer.effect: MultiEffect {
        shadowEnabled: !root.insetPressed
        shadowColor: Style.shadowColor
        shadowBlur: Style.shadowBlur
        blurMax: Style.shadowBlurMax
        shadowOpacity: Style.shadowOpacity
        shadowVerticalOffset: Style.shadowYOffset
        autoPaddingEnabled: true
    }
    /* Always the surface colour. This used to fall back to Style.solidSurface
       unless `glass` was set, which meant a notification card — which never
       set it — was painted an opaque hardcoded value and threw its themed
       colour away. A theme could set card.background to anything at all and
       nothing changed. If a caller wants an opaque surface it should say so
       in surfaceColor; `glass` decides the *edge* and whether the backdrop
       effect is requested, not whether the theme is honoured. */
    /* Square off the bottom when something is stacked directly beneath this
       panel, so the two meet flush. A rounded bottom corner pulls the outline
       away from each end, and the wedge of backdrop that leaves cannot be
       filled from below: a sheet extending up behind a translucent card
       composes with it and darkens the overlap. Removing the corner removes
       the wedge. */
    property bool flatBottom: false
    /* Optional edge override; unset keeps the legacy glass/plain choice. */
    property var edgeColor: undefined
    /* Set by a popup while one of its content blocks is expanding or
       collapsing: the height then changes every frame, and rebuilding the
       window's blur region per frame is exactly the cost we avoid. The owner
       refreshes once when the animation finishes. */
    property bool deferResizeBlur: false

    color: "transparent"
    radius: Style.pill ? height / 2 : Style.osdRadius
    bottomLeftRadius: flatBottom ? 0 : radius
    bottomRightRadius: flatBottom ? 0 : radius
    antialiasing: true

    /* ---- Explicit shadow layers (new themes) ----------------------------
       Each layer is a rounded rectangle in the shadow colour, offset from the
       panel and blurred with MultiEffect. Drawn before the fill so only the
       part outside the panel is seen. */
    Repeater {
        model: root.layeredShadow ? Style.shadowLayers : []
        delegate: Rectangle {
            required property var modelData
            visible: root.shadow && !root.insetPressed && !(modelData.inset === true)
            x: (root.width - width) / 2 + (modelData.x || 0)
            y: (root.height - height) / 2 + (modelData.y || 0)
            width: root.width + 2 * (modelData.spread || 0)
            height: root.height + 2 * (modelData.spread || 0)
            radius: Math.max(0, root.radius + (modelData.spread || 0))
            color: modelData.color
            antialiasing: true
            layer.enabled: visible
            layer.effect: MultiEffect {
                blurEnabled: true
                blur: 1.0
                blurMax: Math.max(1, modelData.blur || 0)
                autoPaddingEnabled: true
            }
        }
    }

    /* Surface fill. The root itself is transparent so shadow layers can sit
       behind the fill while still being children of this item. */
    Rectangle {
        id: fill
        anchors.fill: parent
        radius: root.radius
        topLeftRadius: root.radius
        topRightRadius: root.radius
        bottomLeftRadius: root.bottomLeftRadius
        bottomRightRadius: root.bottomRightRadius
        color: root.surfaceColor
        antialiasing: true
    }

    /* ---- Inset (pressed) shadows ---------------------------------------
       CSS inset shadows are approximated with four inner edge gradients per
       layer. A positive x/y puts the shade on the top/left inside edges; a
       negative offset puts the highlight on the bottom/right, as the soft
       theme's pressed style asks for. */
    Repeater {
        model: root.insetPressed
               ? Style.pressedShadowLayers : []
        delegate: Item {
            required property var modelData
            anchors.fill: parent
            visible: modelData.inset !== false

            Rectangle {
                readonly property int spread: Math.max(1, Math.round(modelData.blur || 1))
                visible: (modelData.y || 0) >= 0
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                height: Math.min(parent.height, spread)
                topLeftRadius: root.radius
                topRightRadius: root.radius
                color: "transparent"
                gradient: Gradient {
                    orientation: Qt.Vertical
                    GradientStop { position: 0.0; color: modelData.color }
                    GradientStop { position: 1.0; color: "transparent" }
                }
            }
            Rectangle {
                readonly property int spread: Math.max(1, Math.round(modelData.blur || 1))
                visible: (modelData.x || 0) >= 0
                anchors.left: parent.left
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                width: Math.min(parent.width, spread)
                topLeftRadius: root.radius
                bottomLeftRadius: root.bottomLeftRadius
                color: "transparent"
                gradient: Gradient {
                    orientation: Qt.Horizontal
                    GradientStop { position: 0.0; color: modelData.color }
                    GradientStop { position: 1.0; color: "transparent" }
                }
            }
            Rectangle {
                readonly property int spread: Math.max(1, Math.round(modelData.blur || 1))
                visible: (modelData.y || 0) < 0
                anchors.bottom: parent.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                height: Math.min(parent.height, spread)
                bottomLeftRadius: root.bottomLeftRadius
                bottomRightRadius: root.bottomRightRadius
                color: "transparent"
                gradient: Gradient {
                    orientation: Qt.Vertical
                    GradientStop { position: 0.0; color: "transparent" }
                    GradientStop { position: 1.0; color: modelData.color }
                }
            }
            Rectangle {
                readonly property int spread: Math.max(1, Math.round(modelData.blur || 1))
                visible: (modelData.x || 0) < 0
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                width: Math.min(parent.width, spread)
                topRightRadius: root.radius
                bottomRightRadius: root.bottomRightRadius
                color: "transparent"
                gradient: Gradient {
                    orientation: Qt.Horizontal
                    GradientStop { position: 0.0; color: "transparent" }
                    GradientStop { position: 1.0; color: modelData.color }
                }
            }
        }
    }




    /* Blur only the panel itself. The surface animates by opacity alone, so
       this region is set once per resize rather than churned every frame of a
       slide — each call is a Wayland protocol round trip. */
    /* Specular sheen: light catches the upper face of a pane. Drawn as a
       gradient inside the rounded rect rather than as a separate strip — an
       earlier attempt anchored a 1px line with margins and it landed *below*
       the edge, reading as a stray rule across the surface.

       Deliberately top-only. A directional edge — lit along the top, shaded
       along the bottom, the border-top-color / border-bottom-color split the
       glass references use — was tried and removed. It works, but only over a
       dark backdrop: the lip is white, so over a light window there is nothing
       for it to lighten and the effect simply vanishes. That left a surface
       that changed character depending on what was behind it, which is the
       same failure the card alpha was just tuned to avoid. Separation on light
       backgrounds is the shadow's job, not the edge's. */
    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        visible: true
        gradient: Gradient {
            GradientStop { position: 0.0;  color: root.glass ? Style.glassSheen : Style.cardSheen }
            GradientStop { position: 0.45; color: "transparent" }
        }
    }

    /* The edge is its own rectangle laid over the fill, not the panel's
       border. A Rectangle's border *replaces* the fill in its band rather than
       sitting on it, so the outline was a one-pixel ring of 24% white with
       none of the 84% surface behind it: three-quarters see-through where the
       body is a sixth. Over an even backdrop that reads as a lit rim, but
       wherever the backdrop changes at the edge it becomes a window onto the
       blur. Over Spotify the top of the OSD sat on the black rule under its
       search bar, the blur under the pill averaged the blue below, and the
       ring drew that blue as a bright bar along the top. Laid over the fill,
       the edge only ever lightens the surface, and the corner staircase of
       the blur region (see roundedRegion()) sits under the same density as
       the rest of the panel instead of under a nearly clear ring. */
    Rectangle {
        anchors.fill: parent
        radius: root.radius
        bottomLeftRadius: root.bottomLeftRadius
        bottomRightRadius: root.bottomRightRadius
        color: "transparent"
        border.color: root.edgeColor !== undefined
                      ? root.edgeColor
                      : (root.glass ? Style.glassEdge : Style.edgeOuter)
        border.width: Style.edgeWidth
        antialiasing: true
    }

    function refreshBlur() {
        if (!Window.window)
            return
        const p = mapToItem(null, 0, 0)
        const r = Qt.rect(p.x, p.y, width, height)

        /* The input region is registered for every panel, glass or not.
           It used to sit behind the `glass` guard, so a plain panel — a
           notification card, for one — registered nothing, the aggregate
           came out empty, and the mask fell back to the whole window. That
           made the transparent shadow padding swallow clicks meant for
           whatever was underneath. */
        Surface.setPanelRegion(Window.window, root, r, root.radius)

        /* Register rather than set: several panels share one window and a
           direct call would wipe the others' regions. */
        if (glass && Style.glassEnabled) {
            Surface.applyContrast(Window.window, r, root.radius,
                                  Style.bgContrast, Style.bgIntensity, Style.bgSaturation)
        }
    }

    /* Note: binding to mapToItem(null, 0, 0) does NOT work as a way to track
       absolute position — QML will not re-evaluate it when an ancestor moves.
       Whoever owns the moving item has to call refreshBlur(); see the
       onYChanged in NotificationCard. */
    Component.onCompleted: refreshBlur()
    onWidthChanged: refreshBlur()
    onHeightChanged: if (!deferResizeBlur) refreshBlur()
    onRadiusChanged: refreshBlur()
    Component.onDestruction: if (Window.window) Surface.clearPanelRegion(Window.window, root)
}
