// node tests/e2e/look.mjs <out.png> [js to run first]
import { connect } from "./cdp.mjs";
const app = await connect();
if (process.argv[3]) console.log(await app.evaluate(process.argv[3]));
await new Promise((r) => setTimeout(r, 700));
await app.shot(process.argv[2]);
if (app.log.length) console.log("errors:", app.log);
app.close();
