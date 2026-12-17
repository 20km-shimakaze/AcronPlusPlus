import{aJ as n}from"./theme-mode-Z1hvfpbU.js";import{t as r}from"./i18n-DH5ms509.js";function i(){return n([r("将采集经过本地网关的请求和响应正文，包括协议转换前后的内容。正文可能含提示词、对话历史、代码、文件内容和密钥。"),r("报文只存内存，最多保留最近 80 条，每阶段最多 192 KiB。没有固定过期时间，超限时替换最早的记录，清空请求日志或进程退出时清除。"),r("开关会保存。关闭只停止新采集，不清除已有报文。")].join(`

`),{title:r("开启报文抓包？"),confirmText:r("开启抓包"),danger:!0})}export{i as c};
