let csmtMap = null;
let geoJsonLayer = null;
let regionLayersByCode = {};
let activeHoverTooltip = null;
window.INDONESIA_REGIONS = [];

function getRegionCodeFromProps(props) {
    const rawId = props.id !== undefined ? props.id : (props.KODE_PROV || props.ID || props.kode || "00");
    return "PROV-" + String(rawId).trim();
}

function getRegionNameFromProps(props) {
    return (props.PROVINSI || props.Propinsi || props.name || "Wilayah Tidak Dikenal").toString().trim();
}

function buildRegionTooltipHtml(code, name) {
    const count = getDocCountForRegion(code);
    const statusText = count > 0
        ? "<span class=\"text-emerald-400 font-semibold\">" + count + " Dokumen Terenkripsi</span>"
        : "<span class=\"text-slate-400\">Tidak ada dokumen akses</span>";
    return "<strong>" + name + "</strong> <span class=\"text-[10px] text-slate-400\">(" + code + ")</span><br>" + statusText;
}

async function initGeospatialMap() {
    csmtMap = L.map("map", {
        center: new Array(-2.4, 118.0),
        zoom: 5,
        minZoom: 4,
        maxZoom: 12,
        zoomControl: false,
    });

    L.control.zoom({ position: "bottomright" }).addTo(csmtMap);

    const arcgisHost = "server." + "arcgisonline.com";
    const basePrefix = "https://" + arcgisHost + "/ArcGIS/rest/services/Canvas/";
    L.tileLayer(basePrefix + "World_Dark_Gray_Base/MapServer/tile/{z}/{y}/{x}", {
        attribution: "Tiles &copy; Esri | CSMT PQC Spatial",
        maxZoom: 16,
    }).addTo(csmtMap);

    L.tileLayer(basePrefix + "World_Dark_Gray_Reference/MapServer/tile/{z}/{y}/{x}", {
        maxZoom: 16,
        pane: "overlayPane",
    }).addTo(csmtMap);

    activeHoverTooltip = L.tooltip({ sticky: true, className: "region-tooltip", direction: "top", offset: new Array(0, -8) });

    try {
        const res = await fetch("/data/indonesia.geojson");
        const geoData = await res.json();
        const regionsList = new Array();
        regionLayersByCode = {};

        geoJsonLayer = L.geoJSON(geoData, {
            style: (feature) => getPolygonStyle(feature, 0),
            onEachFeature: (feature, layer) => {
                const code = getRegionCodeFromProps(feature.properties);
                const name = getRegionNameFromProps(feature.properties);
                regionsList.push({ code, name });
                regionLayersByCode[code] = { layer, feature, name };

                layer.on({
                    mouseover: (e) => {
                        const target = e.target;
                        target.setStyle({ weight: 2.5, color: "#38bdf8", fillOpacity: 0.45 });
                        target.bringToFront();
                        activeHoverTooltip.setContent(buildRegionTooltipHtml(code, name)).setLatLng(e.latlng);
                        if (!csmtMap.hasLayer(activeHoverTooltip)) activeHoverTooltip.addTo(csmtMap);
                    },
                    mousemove: (e) => {
                        if (activeHoverTooltip) activeHoverTooltip.setLatLng(e.latlng);
                    },
                    mouseout: (e) => {
                        const count = getDocCountForRegion(code);
                        e.target.setStyle(getPolygonStyle(feature, count));
                        if (activeHoverTooltip && csmtMap.hasLayer(activeHoverTooltip)) {
                            csmtMap.removeLayer(activeHoverTooltip);
                        }
                    },
                    click: () => {
                        const pad = new Array(40, 40);
                        csmtMap.flyToBounds(layer.getBounds(), { padding: pad, maxZoom: 7, duration: 0.8 });
                        if (typeof openRegionDrawer === "function") openRegionDrawer(code, name);
                    },
                });
            },
        }).addTo(csmtMap);

        regionsList.sort((a, b) => a.name.localeCompare(b.name));
        window.INDONESIA_REGIONS = regionsList;
        if (typeof populateRegionDropdowns === "function") populateRegionDropdowns();
    } catch (err) {
        console.error("Gagal memuat GeoJSON Indonesia:", err);
        if (typeof showToast === "function") showToast("Gagal memuat layer poligon Indonesia", "error");
    }
}

function getPolygonStyle(feature, docCount) {
    if (docCount > 0) {
        return { color: "#10b981", weight: 1.8, opacity: 0.9, fillColor: "#10b981", fillOpacity: Math.min(0.22 + docCount * 0.06, 0.55) };
    }
    return { color: "#38bdf8", weight: 1.1, opacity: 0.55, fillColor: "#0f172a", fillOpacity: 0.25 };
}

function getDocCountForRegion(regionCode) {
    if (!window.APP_STATE) return 0;
    const myCount = (window.APP_STATE.myFiles || new Array()).filter((f) => f.region_code === regionCode).length;
    const sharedCount = (window.APP_STATE.sharedFiles || new Array()).filter((f) => f.region_code === regionCode).length;
    return myCount + sharedCount;
}

function refreshMapPolygons() {
    let activeZones = 0;
    Object.entries(regionLayersByCode).forEach(([code, entry]) => {
        const count = getDocCountForRegion(code);
        if (count > 0) activeZones++;
        entry.layer.setStyle(getPolygonStyle(entry.feature, count));
    });
    const telZones = document.getElementById("tel-zones");
    if (telZones) telZones.textContent = activeZones + " Provinsi";
}

function focusRegionOnMap(regionCode) {
    if (!regionCode || !regionLayersByCode[regionCode]) return;
    if (typeof switchView === "function") switchView("map");
    const entry = regionLayersByCode[regionCode];
    const pad = new Array(40, 40);
    csmtMap.flyToBounds(entry.layer.getBounds(), { padding: pad, maxZoom: 7, duration: 0.9 });
    if (typeof openRegionDrawer === "function") openRegionDrawer(regionCode, entry.name);
}