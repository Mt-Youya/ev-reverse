//! Single source of truth for collection -> R2 prefix and collection -> Bilibili BV mappings.

/// BVs that must never receive appended parts (e.g. watermarked submissions replaced by a clean one).
pub const SUPERSEDED: &[&str] = &["BV1o2hk6fEX6"];

/// Optional `(collection_title, &[(local_filename, bili_part_title)])` overrides.
/// Currently empty: no collection requires an alias.
pub const PART_ALIASES: &[(&str, &[(&str, &str)])] = &[];

/// Verified mapping of local collection path -> Bilibili BV ids (all 74 collections).
pub const BILI_BY_COLLECTION: &[(&str, &[&str])] = &[
    ("AI 大全栈/AI/Agents底层逻辑", &["BV1vTeS6nEQs"]),
    ("AI 大全栈/AI/LangGraph工作流开发", &["BV1Y3eS6mE7N"]),
    ("AI 大全栈/Python/Python语言核心精讲", &["BV1mLe36hE3G"]),
    ("AI 大全栈/Python/Python框架", &["BV1Cpe36dEyK"]),
    ("AI 大全栈/Python/数据科学工具包", &["BV19beU6jExR"]),
    ("AI 大全栈/通识/数据库", &["BV1mTe86UErP"]),
    ("AI 大全栈/通识/OAuth2", &["BV1mTe86UEck"]),
    ("AI 大全栈/通识/RBAC", &["BV1TTe86SEZ2"]),
    ("WebGIS课程/WebGIS地理概念", &["BV1hthq6qET3"]),
    ("WebGIS课程/OpenLayers框架详解", &["BV1vnhq6GEHa"]),
    ("WebGIS课程/OpenLayers项目实战", &["BV1eWhq6gEJc"]),
    ("WebGIS课程/Leaflet框架详解", &["BV1s6hq6bEPy"]),
    ("WebGIS课程/Mapbox框架详解", &["BV1Kqhq6aEHt"]),
    ("WebGIS课程/高德 API与AntV L7", &["BV1xzhq6FECQ"]),
    ("WebGIS课程/地理图形设计与数据服务", &["BV1Lfhq6jEHf"]),
    ("WebGIS课程/Cesium基础入门", &["BV14ihq6wEUx"]),
    ("WebGIS课程/Cesium高级进阶", &["BV1THh66uEzq"]),
    ("WebGIS课程/Cesium项目实战", &["BV18Gh66LERW"]),
    (
        "AI 大全栈/AI/LangChain + DeepAgent 开发实战",
        &["BV137hk6SE1T"],
    ),
    ("前端架构课程/LangChain", &["BV1QZhk6HEr3"]),
    ("前端架构课程/LangGraph", &["BV13Rhk6sE1b"]),
    ("前端架构课程/NestJS", &["BV19Qhk6xEiM"]),
    ("前端架构课程/企业级监控平台全栈架构设计", &["BV1VVhk6pEet"]),
    ("前端架构课程/企业级文档协同实践", &["BV135hk6QEjG"]),
    (
        "前端架构课程/音视频实时互动技术",
        &["BV1o2hk6fEX6", "BV1FdhE6iExc"],
    ),
    ("前端架构课程/微前端架构实战", &["BV1Zph86oEMZ"]),
    ("前端架构课程/CSS企业应用方案", &["BV1wchW6UEDC"]),
    ("前端架构课程/微前端", &["BV1ZghW6rEjT"]),
    ("前端架构课程/工程管理实战", &["BV1K9hp6WEyX"]),
    ("前端架构课程/D3.js", &["BV1bwhn6nEoX"]),
    ("前端架构课程/前端测试框架", &["BV1hfhJ6pE7E"]),
    ("前端架构课程/前端工具链", &["BV1zqhb6bE1W"]),
    ("前端架构课程/新自定义脚手架", &["BV1P1aw6AEoB"]),
    ("前端架构课程/Electron", &["BV1zdaw6sEbr"]),
    ("前端架构课程/React源码分析", &["BV1p5aP6wEBm"]),
    ("前端架构课程/文档协同", &["BV1A5aP6wEam"]),
    ("前端架构课程/脚手架技术内幕", &["BV1YXaA6jEC5"]),
    ("前端架构课程/运维自动化项目实战", &["BV13XaA6jE8n"]),
    ("前端架构课程/vite深度剖析", &["BV1w5aP6AE5S"]),
    ("前端架构课程/前端服务监控", &["BV1p8ac6WEJs"]),
    ("前端架构课程/rollup", &["BV1n8ac6WE6M"]),
    ("前端架构课程/国际化（i18n）", &["BV1jtaP6pEc5"]),
    ("前端架构课程/企业级包管理方案", &["BV1H5aP6wEBX"]),
    ("前端架构课程/esbuild", &["BV1H8ac6WEfW"]),
    ("鸿蒙Next课程/HarmonyOS Next SDK", &[]),
    ("鸿蒙Next课程/ArkUI应用框架", &[]),
    ("鸿蒙Next课程/HarmonyOS应用模型", &[]),
    ("鸿蒙Next课程/HarmonyOS Next 特色与生态", &[]),
    ("鸿蒙Next课程/坚果驾考", &[]),
    ("鸿蒙Next课程/实战案例-简记", &[]),
    ("鸿蒙Next课程/daysmatter", &[]),
    ("鸿蒙Next课程/实战案例-华夏旅行者", &[]),
    ("鸿蒙Next课程/鸿蒙就业指导", &["BV1zAaN6tE51"]),
    ("鸿蒙Next课程/鸿蒙认证考试辅导", &["BV1JAaN6bEHp"]),
    ("前端课程/求职之道极速版", &[]),
    ("前端课程/求职之道常规版", &[]),
    ("前端架构课程/前端+AI（基础篇）", &["BV1wBx16NEeq"]),
    ("前端架构课程/React源码解析", &["BV1Prpb6EE9L"]),
    ("前端架构课程/vue源码解析(新)", &["BV1LJpb6aEKG"]),
    ("前端架构课程/vue源码分析", &["BV1hExC6gEDy"]),
    ("前端架构课程/vue-router源码分析", &["BV1gVpn6eEri"]),
    ("前端架构课程/从零实现Coding Agent", &["BV1fFxC6pERy"]),
    ("前端架构课程/AI平台篇（扣子&Dify）", &["BV1xSxk6FEc2"]),
    ("前端架构课程/通用组件库开发", &["BV1BopJ6LEij"]),
    ("前端架构课程/浏览器插件开发", &["BV1QTp86bEz9"]),
    ("前端架构课程/Recoil源码分析", &["BV1MEpn6cEBP"]),
    ("前端架构课程/pinia源码", &["BV1WhaN6uES5"]),
    ("前端架构课程/RxJS", &["BV1wdaP6PEZh"]),
    ("前端架构课程/主题切换", &["BV1xhaN6uE7p"]),
    ("AI 大全栈/AI/项目_LangGraph实现AI漫剧", &["BV1KApg6hEq7"]),
    ("AI 大全栈/AI/Agent观测与评估", &["BV1LCpu65EzC"]),
    ("AI 大全栈/AI/项目：Agent基础设施建设", &["BV1HLpG6cE1F"]),
    (
        "AI 大全栈/AI/项目：飞书知识库RAG系统实战",
        &["BV1Qkxc6XEPB"],
    ),
    ("AI 大全栈/AI/项目：AI 短视频工作流", &["BV1Kr1CzPE74"]),
];

/// Verified mapping of local collection path -> R2 key prefix (all 74 collections).
pub const R2_BY_COLLECTION: &[(&str, &str)] = &[
    ("AI 大全栈/AI/Agents底层逻辑", "videos/ai/agents/duyi-edu/"),
    (
        "AI 大全栈/AI/LangGraph工作流开发",
        "videos/ai/langgraph/duyi-edu/",
    ),
    (
        "AI 大全栈/AI/LangChain + DeepAgent 开发实战",
        "videos/ai/langchain/duyi-edu/",
    ),
    (
        "AI 大全栈/Python/Python语言核心精讲",
        "videos/python/basic/duyi-edu/",
    ),
    (
        "AI 大全栈/Python/Python框架",
        "videos/python/framework/duyi-edu/",
    ),
    (
        "AI 大全栈/Python/数据科学工具包",
        "videos/python/math-tools/duyi-edu/",
    ),
    (
        "AI 大全栈/通识/数据库",
        "videos/database/postgresql/duyi-edu/",
    ),
    ("AI 大全栈/通识/OAuth2", "videos/auth/oauth2/duyi-edu/"),
    ("AI 大全栈/通识/RBAC", "videos/auth/RBAC/duyi-edu/"),
    (
        "WebGIS课程/WebGIS地理概念",
        "videos/3D/webgis/basic/duyi-edu/",
    ),
    (
        "WebGIS课程/OpenLayers框架详解",
        "videos/3D/openlayers/framework/duyi-edu/",
    ),
    (
        "WebGIS课程/OpenLayers项目实战",
        "videos/3D/openlayers/basic/duyi-edu/",
    ),
    (
        "WebGIS课程/Leaflet框架详解",
        "videos/3D/leaflet/framework/duyi-edu/",
    ),
    (
        "WebGIS课程/Mapbox框架详解",
        "videos/3D/mapbox/framework/duyi-edu/",
    ),
    (
        "WebGIS课程/高德 API与AntV L7",
        "videos/3D/gmap/api/duyi-edu/",
    ),
    (
        "WebGIS课程/地理图形设计与数据服务",
        "videos/3D/geography/graphics/duyi-edu/",
    ),
    (
        "WebGIS课程/Cesium基础入门",
        "videos/3D/cesium/basic/duyi-edu/",
    ),
    (
        "WebGIS课程/Cesium高级进阶",
        "videos/3D/cesium/advanced/duyi-edu/",
    ),
    (
        "WebGIS课程/Cesium项目实战",
        "videos/3D/cesium/course/duyi-edu/",
    ),
    (
        "前端架构课程/LangChain",
        "videos/ai/langchain/architecture-duyi-edu/",
    ),
    (
        "前端架构课程/LangGraph",
        "videos/ai/langgraph/architecture-duyi-edu/",
    ),
    (
        "前端架构课程/NestJS",
        "videos/backend/nodejs/nestjs/duyi-edu/",
    ),
    (
        "前端架构课程/企业级监控平台全栈架构设计",
        "videos/frontend/enterprise-monitoring/duyi-edu/",
    ),
    (
        "前端架构课程/企业级文档协同实践",
        "videos/frontend/doc-collaboration/duyi-edu/",
    ),
    (
        "前端架构课程/音视频实时互动技术",
        "videos/frontend/realtime-media/duyi-edu/",
    ),
    (
        "前端架构课程/工程管理实战",
        "videos/frontend/engineering-management/duyi-edu/",
    ),
    ("前端架构课程/D3.js", "videos/frontend/d3js/duyi-edu/"),
    (
        "前端架构课程/CSS企业应用方案",
        "videos/frontend/css-enterprise/duyi-edu/",
    ),
    (
        "前端架构课程/前端工具链",
        "videos/frontend/toolchain/duyi-edu/",
    ),
    (
        "前端架构课程/前端测试框架",
        "videos/frontend/testing/duyi-edu/",
    ),
    (
        "前端架构课程/微前端",
        "videos/frontend/micro-frontend/duyi-edu/",
    ),
    (
        "前端架构课程/微前端架构实战",
        "videos/frontend/micro-frontend/architecture-duyi-edu/",
    ),
    (
        "前端架构课程/新自定义脚手架",
        "videos/frontend/scaffolding/duyi-edu/",
    ),
    (
        "前端架构课程/Electron",
        "videos/frontend/electron/duyi-edu/",
    ),
    (
        "前端架构课程/React源码分析",
        "videos/frontend/react-internals/duyi-edu/",
    ),
    (
        "前端架构课程/文档协同",
        "videos/frontend/doc-sync/duyi-edu/",
    ),
    (
        "前端架构课程/脚手架技术内幕",
        "videos/frontend/scaffolding-internals/duyi-edu/",
    ),
    (
        "前端架构课程/vite深度剖析",
        "videos/frontend/vite/duyi-edu/",
    ),
    ("前端架构课程/rollup", "videos/frontend/rollup/duyi-edu/"),
    ("前端架构课程/esbuild", "videos/frontend/esbuild/duyi-edu/"),
    (
        "前端架构课程/前端服务监控",
        "videos/frontend/service-monitoring/duyi-edu/",
    ),
    (
        "前端架构课程/国际化（i18n）",
        "videos/frontend/i18n/duyi-edu/",
    ),
    (
        "前端架构课程/企业级包管理方案",
        "videos/frontend/package-management/duyi-edu/",
    ),
    (
        "前端架构课程/运维自动化项目实战",
        "videos/backend/ops-automation/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/HarmonyOS Next SDK",
        "videos/harmonyos/next-sdk/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/ArkUI应用框架",
        "videos/harmonyos/arkui/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/HarmonyOS应用模型",
        "videos/harmonyos/app-model/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/HarmonyOS Next 特色与生态",
        "videos/harmonyos/ecosystem/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/坚果驾考",
        "videos/harmonyos/driving-test/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/实战案例-简记",
        "videos/harmonyos/case-notes/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/daysmatter",
        "videos/harmonyos/daysmatter/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/实战案例-华夏旅行者",
        "videos/harmonyos/case-traveler/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/鸿蒙就业指导",
        "videos/harmonyos/career/duyi-edu/",
    ),
    (
        "鸿蒙Next课程/鸿蒙认证考试辅导",
        "videos/harmonyos/certification/duyi-edu/",
    ),
    (
        "前端课程/求职之道极速版",
        "videos/career/job-hunt-fast/duyi-edu/",
    ),
    (
        "前端课程/求职之道常规版",
        "videos/career/job-hunt-standard/duyi-edu/",
    ),
    (
        "前端架构课程/前端+AI（基础篇）",
        "videos/frontend/ai-basics/duyi-edu/",
    ),
    (
        "前端架构课程/React源码解析",
        "videos/frontend/react-source/duyi-edu/",
    ),
    (
        "前端架构课程/vue源码解析(新)",
        "videos/frontend/vue-source/duyi-edu/",
    ),
    (
        "前端架构课程/vue源码分析",
        "videos/frontend/vue-internals/duyi-edu/",
    ),
    (
        "前端架构课程/vue-router源码分析",
        "videos/frontend/vue-router-source/duyi-edu/",
    ),
    (
        "前端架构课程/从零实现Coding Agent",
        "videos/frontend/coding-agent/duyi-edu/",
    ),
    (
        "前端架构课程/AI平台篇（扣子&Dify）",
        "videos/ai/platform-coze-dify/duyi-edu/",
    ),
    (
        "前端架构课程/通用组件库开发",
        "videos/frontend/component-library/duyi-edu/",
    ),
    (
        "前端架构课程/浏览器插件开发",
        "videos/frontend/browser-extension/duyi-edu/",
    ),
    (
        "前端架构课程/Recoil源码分析",
        "videos/frontend/recoil-source/duyi-edu/",
    ),
    (
        "前端架构课程/pinia源码",
        "videos/frontend/pinia-source/duyi-edu/",
    ),
    ("前端架构课程/RxJS", "videos/frontend/rxjs/duyi-edu/"),
    (
        "前端架构课程/主题切换",
        "videos/frontend/css/theme-switching/duyi-edu/",
    ),
    (
        "AI 大全栈/AI/Agent观测与评估",
        "videos/ai/agent-observability/duyi-edu/",
    ),
    (
        "AI 大全栈/AI/项目_LangGraph实现AI漫剧",
        "videos/ai/langgraph-comic/duyi-edu/",
    ),
    (
        "AI 大全栈/AI/项目：Agent基础设施建设",
        "videos/ai/agent-infrastructure/duyi-edu/",
    ),
    (
        "AI 大全栈/AI/项目：飞书知识库RAG系统实战",
        "videos/ai/feishu-rag/duyi-edu/",
    ),
    (
        "AI 大全栈/AI/项目：AI 短视频工作流",
        "videos/ai/short-video/duyi-edu/",
    ),
];
