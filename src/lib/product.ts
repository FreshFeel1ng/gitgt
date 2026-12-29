import { name, identifier, version, development } from '../../app.config.json'
/** Compile-time selection; development metadata is removed from production frontend assets. */
const developmentBuild = import.meta.env.DEV || import.meta.env.VITE_GITGT_DEVELOPMENT === 'true'
export const productName = developmentBuild ? development.name : name
/** Match the identifier read by theme-boot.js before the application starts. */
export const productStorageNamespace = developmentBuild ? development.identifier : identifier
export const productVersion = version
