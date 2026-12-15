-- A gate: the start begins a run, the finish banks it. Only the spark
-- counts; afterglows pass through.
export = { role = "start" }

function ready(self)
  self.spark = tree.find("Spark")
  self:connect(self, "body_entered", "on_enter")
end

function on_enter(self, body)
  if body ~= self.spark then
    return
  end
  if self.role == "start" then
    body:call("start_run")
  else
    body:call("finish_run")
  end
end
