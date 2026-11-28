"""清理已核验的库外名称：保留未确认游戏，复用已确认来源，备份后移除已处理项。

默认只读预览。--apply 只作用于开发库，禁止写发布库、运行库；先停止采集器。
已移出记录保留完整归档，处理台账用于避免后续重复采集。
"""
from __future__ import annotations
from collections import Counter,defaultdict
from datetime import datetime,timedelta,timezone
from pathlib import Path
import argparse,hashlib,json,re,sqlite3
from migrate_xhh_appid import connection,single_collector,validate_target,table_digest

ROOT=Path(__file__).resolve().parents[2]
FIELDS=('steam_appid','name','status','hot_rank','checked_at')
DECISIONS_SCHEMA='''CREATE TABLE IF NOT EXISTS extra_name_decisions(
 steam_appid TEXT NOT NULL PRIMARY KEY,
 product_type TEXT NOT NULL,
 decision TEXT NOT NULL,
 reason TEXT NOT NULL,
 checked_at TEXT NOT NULL,
 evidence_sha256 TEXT NOT NULL,
 evidence_file TEXT NOT NULL
)'''
HAN=re.compile(r'[\u3400-\u9fff]')
NON_ZH=re.compile(r'[\u3041-\u3096\u309d-\u309f\u30a1-\u30fa\u30fd-\u30ff\uff66-\uff9f\u1100-\u11ff\uac00-\ud7a3]')

def chinese(value):return bool(value and HAN.search(value) and not NON_ZH.search(value))
def tables(c):return {r[0] for r in c.execute("SELECT name FROM sqlite_master WHERE type='table'")}
def dictionaries(c,sql):
 cursor=c.execute(sql);keys=[d[0] for d in cursor.description]
 return [dict(zip(keys,r)) for r in cursor]

def load_audit(directory):
 directory=Path(directory)
 summary=json.loads((directory/'summary.json').read_text(encoding='utf-8'))
 verification=json.loads((directory/'pcgw/verification.json').read_text(encoding='utf-8'))
 if not summary.get('complete') or not verification.get('verified') or verification.get('invalid_only_title_response_games')!=0:
  raise ValueError('审查尚未完成或标题核验未通过，不能清理')
 data=(directory/'results.json').read_bytes()
 rows=json.loads(data)
 targets=json.loads((directory/'targets.json').read_text(encoding='utf-8'))
 if len(rows)!=len({r['steam_appid'] for r in rows}) or {r['steam_appid'] for r in rows}!={r['steam_appid'] for r in targets}:
  raise ValueError('审查目标不完整或主键重复')
 if any(r['kind'] not in ('game','dlc','software','music') for r in rows):raise ValueError('存在未确认商品类型')
 if any(r['kind']=='game' and r['idlookup_status'] not in ('mapped','unmapped') for r in rows):raise ValueError('游戏核验不完整')
 if verification.get('valid_title_response_games')!=sum(r['kind']=='game' for r in rows):raise ValueError('有效标题核验数量不符')
 return rows,targets,hashlib.sha256(data).hexdigest(),str(directory/'results.json')

def make_plan(c,rows,targets,digest,evidence_file):
 original={r['steam_appid']:tuple(r[k] for k in FIELDS) for r in targets}
 source={r['steam_appid']:tuple(r[k] for k in FIELDS) for r in dictionaries(c,'SELECT * FROM extra_names')}
 review={r['steam_appid']:r for r in rows}
 if len(original)!=len(targets) or set(original)!=set(review):raise ValueError('审查主键不一致')
 keep={a for a,r in review.items() if r['kind']=='game' and not r['pcgw_pages']}
 remove=set(review)-keep
 present=tables(c)
 if 'extra_name_decisions' in present:
  old={r[0]:(r[1],r[2]) for r in c.execute('SELECT steam_appid,decision,evidence_sha256 FROM extra_name_decisions')}
  if all(a in old and old[a][1]==digest for a in review) and not(remove&set(source)) and keep<=set(source):
   return {'already_applied':True,'retained':len(keep),'removed':len(remove),'evidence_sha256':digest}
 if not set(review)<=set(source) or any(source[a]!=original[a] for a in original):
  raise ValueError('原始暂存记录已变化；先重新审查，不覆盖或删除变化后的数据')
 names={r['steam_appid']:r for r in dictionaries(c,'SELECT * FROM xhh_names')}
 main=defaultdict(list)
 for g in dictionaries(c,'SELECT pcgw_id,steam_appid,name_zh FROM games'):
  main[str(g['steam_appid'])].append(g)
 promotions=[];fills=[];decisions=[]
 for a,r in review.items():
  if a in keep:decision='pending_identity';reason='游戏页面身份尚未确认，保留暂存'
  elif r['kind']!='game':decision='excluded_non_game';reason='已确认是 DLC、软件或原声，不作为独立游戏暂存'
  else:
   decision='promoted_to_xhh';reason='页面身份已确认，名称来源已复用或保留已有独立来源'
   t=dict(zip(FIELDS,original[a]));previous=names.get(a)
   if previous is None:
    chosen={'steam_appid':a,'source':'xiaoheihe','name':t['name'],'status':t['status'],'checked_at':t['checked_at'],'name_en':None,'name_ja':None}
    promotions.append({'action':'insert','before':None,'after':chosen})
   else:
    # An older provisional record must not overwrite the independently collected current source.
    chosen=previous
    promotions.append({'action':'keep_existing','before':previous,'after':previous})
   pageids={p['pageid'] for p in r['pcgw_pages']}
   matches=main.get(a,[])
   if len(matches)==1 and matches[0]['pcgw_id'] in pageids and not(matches[0]['name_zh'] or '').strip() and chosen['status']=='named' and chinese(chosen['name']):
    fills.append({'pcgw_id':matches[0]['pcgw_id'],'steam_appid':a,'before':matches[0]['name_zh'],'after':chosen['name']})
  decisions.append({'steam_appid':a,'product_type':r['kind'],'decision':decision,'reason':reason})
 return {'already_applied':False,'retained':len(keep),'removed':len(remove),'keep_ids':sorted(keep),'remove_ids':sorted(remove),
         'new_unreviewed_retained':len(set(source)-set(review)),'promotions':promotions,'name_fills':fills,'decisions':decisions,
         'evidence_sha256':digest,'evidence_file':evidence_file,'original_rows':[dict(zip(FIELDS,source[a])) for a in sorted(source)]}

def daily_usage(c,day):
 end=(datetime.fromisoformat(day)+timedelta(days=1)).date().isoformat()
 if 'collection_request_days' in tables(c):
  row=c.execute('SELECT baseline,requests FROM collection_request_days WHERE day=?',(day,)).fetchone()
  if row:return row[0]+row[1]
 if 'xhh_name_history' in tables(c):
  count=c.execute('SELECT COUNT(*) FROM xhh_name_history WHERE checked_at>=? AND checked_at<?',(day,end)).fetchone()[0]
  count+=c.execute('SELECT COUNT(*) FROM xhh_names n WHERE checked_at>=? AND checked_at<? AND NOT EXISTS(SELECT 1 FROM xhh_name_history h WHERE h.steam_appid=n.steam_appid AND h.checked_at=n.checked_at)',(day,end)).fetchone()[0]
 else:count=c.execute('SELECT COUNT(*) FROM xhh_names WHERE checked_at>=? AND checked_at<?',(day,end)).fetchone()[0]
 count+=c.execute('SELECT COUNT(*) FROM extra_names WHERE checked_at>=? AND checked_at<?',(day,end)).fetchone()[0]
 return count

def apply_plan(c,plan):
 if not c.in_transaction:raise ValueError('必须在独占写事务中执行')
 if plan['already_applied']:return plan
 days={datetime.fromisoformat(r['checked_at']).date().isoformat() for r in plan['original_rows']}
 budget={day:daily_usage(c,day) for day in days}
 c.execute('CREATE TABLE IF NOT EXISTS collection_request_days(day TEXT PRIMARY KEY,baseline INTEGER NOT NULL,requests INTEGER NOT NULL)')
 for day,used in budget.items():c.execute('INSERT OR IGNORE INTO collection_request_days VALUES(?,?,0)',(day,used))
 c.execute(DECISIONS_SCHEMA)
 stamp=datetime.now(timezone.utc).isoformat(timespec='seconds')
 c.executemany('INSERT INTO extra_name_decisions VALUES(?,?,?,?,?,?,?) ON CONFLICT(steam_appid) DO UPDATE SET product_type=excluded.product_type,decision=excluded.decision,reason=excluded.reason,checked_at=excluded.checked_at,evidence_sha256=excluded.evidence_sha256,evidence_file=excluded.evidence_file',
               [(r['steam_appid'],r['product_type'],r['decision'],r['reason'],stamp,plan['evidence_sha256'],plan['evidence_file']) for r in plan['decisions']])
 for p in plan['promotions']:
  if p['action']=='insert':
   r=p['after'];c.execute('INSERT INTO xhh_names(steam_appid,source,name,status,checked_at,name_en,name_ja) VALUES(?,?,?,?,?,?,?)',tuple(r[k] for k in ['steam_appid','source','name','status','checked_at','name_en','name_ja']))
 for r in plan['name_fills']:
  cursor=c.execute("UPDATE games SET name_zh=? WHERE pcgw_id=? AND CAST(steam_appid AS TEXT)=? AND (name_zh IS NULL OR trim(name_zh)='')",(r['after'],r['pcgw_id'],r['steam_appid']))
  if cursor.rowcount!=1:raise ValueError('名称补缺前置条件改变')
 c.executemany('DELETE FROM extra_names WHERE steam_appid=?',[(a,) for a in plan['remove_ids']])
 remaining={r[0] for r in c.execute('SELECT steam_appid FROM extra_names')}
 if set(plan['remove_ids'])&remaining or not set(plan['keep_ids'])<=remaining:raise ValueError('清理后的保留集合不正确')
 if any(daily_usage(c,d)!=used for d,used in budget.items()):raise ValueError('预算历史基线变化')
 return {k:v for k,v in plan.items() if k not in ('original_rows','decisions')}

def apply_file(path,rows,targets,digest,evidence_file,backup_dir):
 path=validate_target(Path(path));backup_dir=Path(backup_dir);backup_dir.mkdir(parents=True,exist_ok=True)
 with single_collector(),single_collector(ROOT.parent/'.workbuddy/steam-name-collection.lock'),connection(path,timeout=0) as c:
  c.execute('BEGIN IMMEDIATE')
  try:
   plan=make_plan(c,rows,targets,digest,evidence_file)
   if plan['already_applied']:c.rollback();return plan
   stamp=datetime.now().strftime('%Y%m%d-%H%M%S-%f');backup=backup_dir/f'full-before-cleanup-{stamp}.db'
   with connection(path.as_uri()+'?mode=ro',uri=True) as source,connection(backup) as destination:
    source.backup(destination)
    if destination.execute('PRAGMA quick_check').fetchone()[0]!='ok':raise ValueError('备份校验失败')
    for table in tables(source):
     if table_digest(source,table)!=table_digest(destination,table):raise ValueError('备份内容不一致：'+table)
   archive=backup_dir/f'extra-names-archive-{stamp}.db'
   with connection(archive) as a:
    a.execute('CREATE TABLE extra_names(steam_appid TEXT PRIMARY KEY,name TEXT,status TEXT,hot_rank INTEGER,checked_at TEXT)')
    a.executemany('INSERT INTO extra_names VALUES(?,?,?,?,?)',[tuple(r[k] for k in FIELDS) for r in plan['original_rows']])
    a.execute('CREATE TABLE metadata(key TEXT PRIMARY KEY,value TEXT)')
    a.execute('INSERT INTO metadata VALUES(?,?)',('plan',json.dumps(plan,ensure_ascii=False)))
    if table_digest(a,'extra_names')!=table_digest(c,'extra_names'):raise ValueError('原始名称归档未完整保留')
   result=apply_plan(c,plan)
   if c.execute('PRAGMA quick_check').fetchone()[0]!='ok':raise ValueError('清理后完整性校验失败')
   if c.execute('PRAGMA foreign_key_check').fetchall():raise ValueError('外键检查失败')
   c.commit()
   return {**result,'backup':str(backup),'backup_sha256':hashlib.sha256(backup.read_bytes()).hexdigest(),'archive':str(archive),'archive_sha256':hashlib.sha256(archive.read_bytes()).hexdigest()}
  except BaseException:c.rollback();raise

def main():
 ap=argparse.ArgumentParser(description=__doc__);ap.add_argument('--db',type=Path,default=ROOT/'scripts/pcgw/database/gmc-dev-full.db')
 ap.add_argument('--audit-dir',type=Path,default=ROOT.parent/'.workbuddy/extra-platform-audit-20261104');ap.add_argument('--apply',action='store_true')
 ap.add_argument('--backup-dir',type=Path,default=ROOT.parent/'.workbuddy-backup/review-cleanup-20261104');ap.add_argument('--report',type=Path)
 args=ap.parse_args();rows,targets,digest,evidence=load_audit(args.audit_dir)
 if args.apply:result=apply_file(args.db,rows,targets,digest,evidence,args.backup_dir)
 else:
  with connection(validate_target(args.db).as_uri()+'?mode=ro',uri=True) as c:result=make_plan(c,rows,targets,digest,evidence)
 if args.report:
  args.report.parent.mkdir(parents=True,exist_ok=True);args.report.write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf-8')
 print(json.dumps({k:v for k,v in result.items() if k not in ('original_rows','decisions','promotions','keep_ids','remove_ids')},ensure_ascii=False,indent=2))

if __name__=='__main__':main()
