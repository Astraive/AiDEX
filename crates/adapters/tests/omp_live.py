"""An OMP that takes commands while it works. The user's message says what the
agent does: `write PATH`, `twice PATH PATH` (two calls at once), `work` (a
command that runs until `go.txt` exists), or anything else, which it answers.
Asked to go on with an interrupted run, it does what the user wanted then.
In the scenario `live-late` a message that comes while OMP says that nothing
runs is taken up a moment later."""
import json, os, queue, re, subprocess, sys, threading, time

EFFORTS={'fixture':['off','low','high'],'small':['off']}

class Aborted(Exception): pass

def serve(peer):
    send, flag, workspace, save = peer['send'], peer['flag'], peer['workspace'], peer['save']
    stubborn=peer['scenario']=='live-stubborn'
    late=peer['scenario']=='live-late'
    lines=queue.Queue()
    def reader():
        for line in sys.stdin: lines.put(line)
        os._exit(0)
    threading.Thread(target=reader,daemon=True).start()
    now={'steering':[],'followUp':[],'effort':'low','model':'fixture','busy':False,'aborts':[],'turns':0}
    decisions={}
    calls,messages=iter(range(1,10**6)),iter(range(1,10**6))
    def respond(r,**fields): send({'type':'response','id':r['id'],'command':r['type'],'success':True,**fields})
    def waiting(): send({'type':'queue_update','steering':now['steering'],'followUp':now['followUp']})
    def handle(line):
        with open(os.path.join(workspace,'omp-received.jsonl'),'a',encoding='utf-8',newline='') as f: f.write(line)
        r=json.loads(line); kind=r['type']
        if kind=='prompt': return r
        if kind=='extension_ui_response':
            assert r['id'] not in decisions,'answered twice'
            decisions[r['id']]=r
        elif kind in('steer','follow_up'):
            if r['message'].startswith('/'): respond(r,success=False,error='Extension commands cannot be queued')
            else:
                now['steering' if kind=='steer' else 'followUp'].append(r['message'])
                waiting(); respond(r)
        elif kind=='abort_and_restore_queue': now['aborts'].append(r)
        elif kind=='get_state':
            with open(flag('--resume'),encoding='utf-8') as f: count=sum(json.loads(line)['type']=='message' for line in f)
            respond(r,data={'sessionId':peer['session'],'messageCount':count,'thinkingLevel':now['effort'],'isSettled':not now['busy'],'isStreaming':now['busy'],'queuedMessages':{'steering':now['steering'],'followUp':now['followUp']}})
        elif kind=='switch_session': respond(r,data={'cancelled':False})
        elif kind=='get_available_thinking_levels': respond(r,data={'levels':EFFORTS[now['model']]})
        elif kind=='set_thinking_level':
            now['effort']=r['level']; respond(r)
        elif kind=='set_model':
            if r['modelId'] in EFFORTS:
                now['model']=r['modelId']; respond(r)
            else: respond(r,success=False,error='Model not found: '+r['modelId'])
        else: respond(r,data={})
        return None
    def pump():
        """Take what came in meanwhile."""
        while True:
            try: line=lines.get_nowait()
            except queue.Empty: break
            assert handle(line) is None,'a prompt during a turn'
        if now['aborts'] and not stubborn: raise Aborted
    def text(delta,message): send({'type':'message_update','assistantMessageEvent':{'type':'text_delta','contentIndex':0,'delta':delta},'message':{'role':'assistant'},'messageId':message})
    def start(tool,args):
        call='call-%d'%next(calls)
        send({'type':'tool_execution_start','toolCallId':call,'toolName':tool,'args':args})
        return call
    def end(call,tool,failed): send({'type':'tool_execution_end','toolCallId':call,'toolName':tool,'result':{'content':[]},'isError':failed})
    def allowed(tool,details):
        if flag('--approval-mode')!='always-ask': return True
        id='ui-%d'%next(calls)
        send({'type':'extension_ui_request','id':id,'method':'select','title':'Allow tool: %s\n%s'%(tool,details),'options':['Approve','Deny']})
        while id not in decisions:
            pump(); time.sleep(.005)
        return decisions[id].get('value')=='Approve'
    def write(call,path):
        ok=allowed('write','Path: '+path+'\nContent:\nx')
        if ok:
            with open(os.path.join(workspace,path),'a') as f: f.write('x')
        end(call,'write',not ok)
    def work():
        call=start('bash',{'command':'work'})
        program='import sys,time\nfor _ in range(600):\n open(sys.argv[1],"a").write("x"); time.sleep(.1)'
        beats=subprocess.Popen([sys.executable,'-c',program,os.path.join(workspace,'beats.txt')],start_new_session=True,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        try:
            while not os.path.exists(os.path.join(workspace,'go.txt')):
                pump(); time.sleep(.005)
        finally:
            beats.kill(); beats.wait()
        end(call,'bash',False)
    def act(message,id):
        interrupted=re.search('<saved-user-intent>(.*)</saved-user-intent>',message)
        words=(json.loads(interrupted[1]) if interrupted else message).split()
        if words[0]=='write': write(start('write',{'path':words[1],'content':'x'}),words[1])
        elif words[0]=='twice':
            both=[(start('write',{'path':path,'content':'x'}),path) for path in words[1:3]]
            for call,path in both: write(call,path)
        elif words[0]=='work': work()
        elif words[0]=='crash': os._exit(3)
        text('did '+words[0],id)
        save('assistant','did '+words[0])
    def turn(r):
        now['busy']=True
        if r:
            respond(r)
            # A conversation that starts names who said what.
            message=r['message'].split('user: ')[-1]
        else: message=(now['steering'] or now['followUp']).pop(0); waiting()
        status='completed'
        try:
            while message is not None:
                save('user',message)
                act(message,'msg-%d'%next(messages))
                pump()
                taken=now['steering'] or now['followUp']
                message=taken.pop(0) if taken else None
                if message is not None: waiting()
        except Aborted: status='aborted'
        now['turns']+=1
        left={name:[{'text':t} for t in now[name]] for name in('steering','followUp')}
        if status=='aborted':
            now['steering'],now['followUp']=[],[]
            if any(left.values()): waiting()
        now['busy']=False
        if r: send({'type':'prompt_result','id':r['id'],'agentInvoked':True,'status':status,'sessionSettled':True})
        send({'type':'session_settled'})
        for abort in now['aborts']: respond(abort,data=left)
        now['aborts']=[]
    while True:
        line=lines.get()
        if late and now['turns']==1 and json.loads(line)['type']=='get_state':
            message=lines.get()
            handle(line)
            time.sleep(.3)
            line=message
        r=handle(line)
        if r is not None or now['steering'] or now['followUp']: turn(r)
