//! Bilibili submission tags, category id, watermark policy, and live-progress focus collections.

/// Default Bilibili partition id for tech/course submissions.
pub const BILI_TID: u32 = 208;

/// Explicitly disable Bilibili's auto-added corner watermark at submission creation/append time.
pub const WATERMARK_OFF: &str = r#"{"watermark":{"state":0}}"#;

/// Default three active collections tracked on the live upload progress dashboard.
pub const PROGRESS_COLLECTIONS: &[(&str, &str)] = &[
    ("漫剧", "AI 大全栈/AI/项目_LangGraph实现AI漫剧"),
    ("飞书 RAG", "AI 大全栈/AI/项目：飞书知识库RAG系统实战"),
    ("AI 短视频", "AI 大全栈/AI/项目：AI 短视频工作流"),
];

/// Local collection path -> comma-separated Bilibili tags (all 57 uploadable collections).
pub const BILI_TAGS: &[(&str, &str)] = &[
    ("前端架构课程/LangChain", "LangChain,大模型,RAG,Agent,LLM"),
    ("前端架构课程/NestJS", "NestJS,Node.js,后端,框架,TypeScript"),
    (
        "前端架构课程/LangGraph",
        "LangGraph,Agent,工作流,LLM,大模型",
    ),
    (
        "AI 大全栈/AI/LangGraph工作流开发",
        "LangGraph,Agent,工作流,LLM,大模型",
    ),
    (
        "前端架构课程/企业级文档协同实践",
        "文档协同,知识库,架构,前端,项目实战",
    ),
    (
        "前端架构课程/企业级监控平台全栈架构设计",
        "前端监控,SDK,Kafka,ClickHouse,架构",
    ),
    (
        "AI 大全栈/AI/LangChain + DeepAgent 开发实战",
        "LangChain,DeepAgent,Agent,大模型,LLM",
    ),
    (
        "前端架构课程/音视频实时互动技术",
        "音视频,WebRTC,实时通信,前端,架构",
    ),
    (
        "前端架构课程/前端工具链",
        "前端,工程化,ESLint,Prettier,Babel",
    ),
    ("AI 大全栈/AI/Agents底层逻辑", "Agent,大模型,LLM,AI,智能体"),
    (
        "AI 大全栈/AI/项目_LangGraph实现AI漫剧",
        "LangGraph,漫剧,分镜,AI绘画,大模型",
    ),
    (
        "AI 大全栈/AI/Agent观测与评估",
        "Langfuse,Tracing,评估器,回归测试,大模型",
    ),
    (
        "AI 大全栈/AI/项目：Agent基础设施建设",
        "AI网关,AgentSpec,沙箱,MinIO,大模型",
    ),
    (
        "AI 大全栈/AI/项目：飞书知识库RAG系统实战",
        "飞书,RAG,向量检索,Milvus,大模型",
    ),
    (
        "AI 大全栈/AI/项目：AI 短视频工作流",
        "短视频,AI,工作流,大模型,项目实战",
    ),
    (
        "前端架构课程/CSS企业应用方案",
        "CSS,Sass,Tailwind,postcss,前端工程化",
    ),
    (
        "前端架构课程/前端测试框架",
        "Jest,单元测试,前端,测试,自动化测试",
    ),
    (
        "前端架构课程/工程管理实战",
        "monorepo,工程化,包管理,CICD,前端",
    ),
    ("前端架构课程/微前端", "微前端,micro-app,qiankun,前端,架构"),
    (
        "前端架构课程/微前端架构实战",
        "微前端,qiankun,无界,模块联邦,架构",
    ),
    (
        "前端架构课程/新自定义脚手架",
        "脚手架,Node.js,CLI,工程化,npm",
    ),
    ("前端架构课程/Electron", "Electron,桌面应用,IPC,跨平台,前端"),
    ("前端架构课程/React源码分析", "React,源码,Fiber,Hooks,调度"),
    (
        "前端架构课程/文档协同",
        "文档协同,协同编辑,架构,项目实战,前端",
    ),
    (
        "前端架构课程/脚手架技术内幕",
        "脚手架,CLI,模板引擎,工程化,Node.js",
    ),
    (
        "前端架构课程/运维自动化项目实战",
        "运维,自动化,部署,Docker,CI",
    ),
    ("前端架构课程/vite深度剖析", "Vite,ESM,HMR,构建,前端工程化"),
    ("前端架构课程/前端服务监控", "前端监控,埋点,性能,SDK,上报"),
    (
        "前端架构课程/rollup",
        "rollup,打包,Tree-shaking,插件,工程化",
    ),
    (
        "前端架构课程/国际化（i18n）",
        "国际化,i18n,前端,格式化,多语言",
    ),
    (
        "前端架构课程/企业级包管理方案",
        "npm,monorepo,包管理,发布,工程化",
    ),
    ("前端架构课程/esbuild", "esbuild,构建,Go,插件,性能"),
    (
        "鸿蒙Next课程/HarmonyOS Next SDK",
        "ArkTS,Ability,UIAbility,SDK,鸿蒙",
    ),
    (
        "鸿蒙Next课程/ArkUI应用框架",
        "ArkUI,声明式,状态管理,组件,鸿蒙",
    ),
    (
        "鸿蒙Next课程/HarmonyOS应用模型",
        "Stage模型,Ability,生命周期,进程,鸿蒙",
    ),
    (
        "鸿蒙Next课程/HarmonyOS Next 特色与生态",
        "元服务,分布式,多设备,生态,鸿蒙",
    ),
    ("鸿蒙Next课程/坚果驾考", "ArkTS,项目实战,题库,页面路由,鸿蒙"),
    (
        "鸿蒙Next课程/实战案例-简记",
        "记事本,数据存储,ArkTS,实战,鸿蒙",
    ),
    ("鸿蒙Next课程/daysmatter", "倒计时,组件,实战,ArkTS,鸿蒙"),
    (
        "鸿蒙Next课程/实战案例-华夏旅行者",
        "旅行,地图,实战,ArkTS,鸿蒙",
    ),
    ("鸿蒙Next课程/鸿蒙就业指导", "就业,简历,面试,鸿蒙,职业规划"),
    ("鸿蒙Next课程/鸿蒙认证考试辅导", "认证,考试,考点,鸿蒙,备考"),
    ("前端课程/求职之道极速版", "求职,简历,面试,前端,职业规划"),
    ("前端课程/求职之道常规版", "求职,简历,面试,职业规划,前端"),
    (
        "前端架构课程/前端+AI（基础篇）",
        "LLM,Prompt,AI编码,提效,前端",
    ),
    (
        "前端架构课程/React源码解析",
        "React,源码,Fiber,Reconciler,Hooks",
    ),
    (
        "前端架构课程/vue源码解析(新)",
        "Vue3,响应式,编译器,渲染器,源码",
    ),
    ("前端架构课程/vue源码分析", "Vue,响应式,虚拟DOM,Diff,源码"),
    (
        "前端架构课程/vue-router源码分析",
        "vue-router,路由,匹配器,导航守卫,源码",
    ),
    (
        "前端架构课程/从零实现Coding Agent",
        "Agent,工具调用,上下文,LLM,实战",
    ),
    (
        "前端架构课程/AI平台篇（扣子&Dify）",
        "扣子,Dify,工作流,编排,LLM",
    ),
    (
        "前端架构课程/通用组件库开发",
        "组件库,设计规范,打包,文档站,工程化",
    ),
    (
        "前端架构课程/浏览器插件开发",
        "Manifest,content script,背景页,消息通信,扩展",
    ),
    (
        "前端架构课程/Recoil源码分析",
        "Recoil,atom,selector,状态,源码",
    ),
    ("前端架构课程/pinia源码", "pinia,store,响应式,插件,Vue3"),
    ("前端架构课程/RxJS", "RxJS,Observable,操作符,调度器,响应式"),
    (
        "前端架构课程/主题切换",
        "CSS变量,设计令牌,暗色模式,主题,工程化",
    ),
];

/// Look up the Bilibili tag string for a collection key.
pub fn bili_tags(collection: &str) -> Option<&'static str> {
    BILI_TAGS
        .iter()
        .find(|(k, _)| *k == collection)
        .map(|(_, tags)| *tags)
}
